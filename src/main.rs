// ================================================================================
//
// Final Project COSC59 Marion Marschalek F008G74
// Rust Internals: Exploring Rust's 'unsafe' through the lense of the compiler
// Build with rustc nightly-2026-11-17 
//
// ================================================================================


#![feature(rustc_private)]

extern crate rustc_driver; 
extern crate rustc_ast;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;

use rustc_ast::Mutability;
use rustc_driver::{Callbacks, Compilation, compiler_entrypoint};
use rustc_hir::def::DefKind;
use rustc_hir::def_id::LocalDefId;
// HIR and THIR both have a Visitor trait, rename, otherwise hella confusing
use rustc_hir::intravisit::{self as hir_visit, Visitor as HirVisitor};
use rustc_interface::interface::Compiler;
use rustc_middle::thir::visit::{self, Visitor as ThirVisitor};
use rustc_middle::thir::{Block, BlockSafety, Expr, ExprKind, Pat, PatKind, Thir};
use rustc_middle::ty::{Ty, TyCtxt, TyKind};
use rustc_span::Span;

struct Case {
	body: LocalDefId,
	span: Span, // links HIR, THIR, and MIR
	what: String,
	hir: String,
	thir: String,
}

// This vector will collect unsafe cases we found to keep track
#[derive(Default)]
struct MyDriver {
	cases: Vec<Case>,
}

//
// DRIVER CALLBACKS
//

impl Callbacks for MyDriver {
	
	// Hook #1 - after expansion we have HIR and THIR available
	fn after_expansion(&mut self, _compiler: &Compiler, tcx: TyCtxt<'_>) -> Compilation {
		
		// iterate over every hir item that owns a body but exclude initializers, we don't own those
		for body in tcx.hir_body_owners () {
			
			// skips initializers, remove if desired
			if tcx.def_kind(body) != DefKind::Fn {
				continue;
			}
			
			// grab THIR representation of node
			let Ok((thir, root)) = tcx.thir_body(body) else { continue };
			let thir = thir.borrow();
			
			// recursively walk the THIR body from root
			let mut finder = Finder {tcx, thir: &thir, body, in_macro_unsafe: false, hits: vec![]};
			finder.visit_expr(&thir[root]);
			
			// for every case we found in THIR go grab HIR 
			for (span, what, thir_dump) in finder.hits {
				let hir = hir_dump(tcx, body, span);
				self.cases.push( Case{body, span, what, hir, thir: thir_dump});
			}
		}
		Compilation::Continue
	}
    
	// Hook #2 - after analysis is finished we have HIR and MIR available, THIR has been discarded
    fn after_analysis(&mut self, _compiler: &Compiler, tcx: TyCtxt<'_>) -> Compilation {
        
        for (n, case) in self.cases.iter().enumerate() {
			// format location info into "file:line:col: line:col"
			let loc = tcx.sess.source_map().span_to_diagnostic_string(case.span);
			println!("\n========== [{}] {} at {}", n + 1, case.what, loc);
			println!("--- HIR\n{}", case.hir);
			println!("--- THIR\n{}", case.thir);
			println!("--- MIR");
			mir_dump(tcx, case.body, case.span); // add MIR
		}
        // Done with analysis; change to Continue if we want a binary
        Compilation::Stop
    }
}

//
// FINDER CORE LOGIC
//

// Finder is the core component of this driver - it is the THIR visitor responsible for 
// finding the 'unsafe' cases in the target code
struct Finder<'a, 'tcx> {
	tcx: TyCtxt<'tcx>,
	thir: &'a Thir<'tcx>,
	body: LocalDefId,
	in_macro_unsafe: bool, 
	hits: Vec<(Span, String, String)>,
}

// Implement the THIR visitor trait for Finder 
// https://doc.rust-lang.org/beta/nightly-rustc/rustc_middle/thir/visit/trait.Visitor.html
impl<'a,'tcx> ThirVisitor<'a,'tcx> for Finder<'a, 'tcx> {
	
	fn thir(&self) -> &'a Thir<'tcx> {
		self.thir 
	}
	
	// we only override visit_block to record whether we're in a macro or not
	fn visit_block(&mut self, block: &'a Block) {
		let saved = self.in_macro_unsafe;
        if let BlockSafety::BuiltinUnsafe = block.safety_mode {
            self.in_macro_unsafe = true;
        }
        visit::walk_block(self, block); // visit the statements inside block
        self.in_macro_unsafe = saved;
	}
	
	fn visit_expr(&mut self, expr: &'a Expr<'tcx>) {
		if let Some(what) = self.classify(expr) {
			if !self.in_macro_unsafe {			// skip macro code 
				let mut p = ThirPrinter{thir: self.thir, out: String::new()};
                p.visit_expr(expr);
                self.hits.push((expr.span, what, p.out));
			}
		}
		visit::walk_expr(self, expr);
	}
	
	fn visit_pat(&mut self, pat: &'a Pat<'tcx>) {
		// we have a union, and we're trying to read a leaf, and we're not inside a macro
		if is_union(pat.ty) && matches!(pat.kind, PatKind::Leaf { .. }) && !self.in_macro_unsafe {
            let mut p = ThirPrinter{thir: self.thir, out: String::new()};
            p.visit_pat(pat);
			
            self.hits.push((pat.span, "union field read via pattern".into(), p.out));
        }
		
        visit::walk_pat(self, pat);
	}
}

// Implement Finder 
impl<'a,'tcx> Finder<'a,'tcx> {
	
	fn classify(&self, expr: &Expr<'tcx>) -> Option<String> {
		let tcx = self.tcx;
        match expr.kind {
      
			// unsafe pointer derefs, extern, static mut, and raw 
            ExprKind::Deref { arg } => match self.thir[arg].kind {
                ExprKind::StaticRef { def_id, .. } if tcx.is_foreign_item(def_id) => {
                    Some("use of extern static".into())
                }
                ExprKind::StaticRef { def_id, .. } if tcx.static_mutability(def_id) == Some(Mutability::Mut) => {
                    Some("use of static mut".into())
                }
                _ if self.thir[arg].ty.is_raw_ptr() => Some("deref of raw pointer".into()),
                _ => None,
            },

            ExprKind::Call { fun, .. } => {
                let fun_ty = self.thir[fun].ty;
                
				// currently skipping anything that isn't a callable function, extend this to 
				// inspect closures as well
                if !fun_ty.is_fn() {
                    return None;
                }
                
                if fun_ty.fn_sig(tcx).safety().is_unsafe() {
                    return Some(format!("call to unsafe function `{fun_ty:?}`"));
                }
                
				// this check is a little obscure, it essentially looks to see if a callee 
				// requires target features but the caller doesn't have any target features enabled
				// the target feature we're looking for here is #[target_feature(enable = "avx2")]
				// TODO: write more specific feature check 
                if let TyKind::FnDef(callee, _) = *fun_ty.kind() {
                    let needs = !tcx.codegen_fn_attrs(callee).target_features.is_empty();
                    let has = !tcx.codegen_fn_attrs(self.body).target_features.is_empty();
                    if needs && !has {
                        return Some(format!("call to target-feature function `{fun_ty:?}`"));
                    }
                }
                None
            }

            ExprKind::Field { lhs, .. } if is_union(self.thir[lhs].ty) => Some("union field access".into()),
            ExprKind::InlineAsm(..) => Some("inline assembly".into()),
            _ => None,
		}
	}
}

// AdtKind knows whether an item is a union 
// https://doc.rust-lang.org/beta/nightly-rustc/rustc_middle/ty/enum.AdtKind.html
fn is_union(ty: Ty<'_>) -> bool {
    if let Some(adt) = ty.ty_adt_def() {
        return adt.is_union();
    }
    false
}

//
// THIR DUMP
//

struct ThirPrinter<'a, 'tcx> {
	thir: &'a Thir<'tcx>,
	out: String,
}

impl<'a, 'tcx> ThirPrinter<'a, 'tcx> {
    fn line(&mut self, text: String) {
        // limit line length
        let text: String = text.chars().take(120).collect();
        self.out += &format!("{}\n", text);
    }
}

// THIR is stored as a tree structure, so to print the full node we need another
// Visitor to walk the children and print everything
impl<'a, 'tcx> ThirVisitor<'a, 'tcx> for ThirPrinter<'a, 'tcx> {
    
	fn thir(&self) -> &'a Thir<'tcx> {
        self.thir
    }

    fn visit_expr(&mut self, expr: &'a Expr<'tcx>) {
		// filter out Scope nodes for cleaner output
        if !matches!(expr.kind, ExprKind::Scope { .. }) {
            self.line(format!("{:?} : {:?}", expr.kind, expr.ty)); 
        }
        visit::walk_expr(self, expr); 
    }

    fn visit_pat(&mut self, pat: &'a Pat<'tcx>) {
        self.line(format!("pattern {:?} : {:?}", pat.kind, pat.ty));
        visit::walk_pat(self, pat);
    }
}

//
// HIR DUMP
//

struct FindHir {
    span: Span,
    found: Option<String>,
}

// Note, HIR visitor, not THIR visitor 
impl<'tcx> HirVisitor<'tcx> for FindHir {
	
	// Get string rep of expressions and patterns that live in the indicated span
    fn visit_expr(&mut self, e: &'tcx rustc_hir::Expr<'tcx>) {
        if self.found.is_none() && e.span == self.span {
            self.found = Some(format!("{:#?}", e.kind));
        }
        hir_visit::walk_expr(self, e);
    }
    fn visit_pat(&mut self, p: &'tcx rustc_hir::Pat<'tcx>) {
        if self.found.is_none() && p.span == self.span {
            self.found = Some(format!("{:#?}", p.kind));
        }
        hir_visit::walk_pat(self, p);
    }
}

// Dump the HIR for a given span, thats the span we got from THIR
fn hir_dump(tcx: TyCtxt<'_>, body: LocalDefId, span: Span) -> String {
    let mut finder = FindHir { span, found: None };
    finder.visit_body(tcx.hir_body_owned_by(body));
    finder.found.unwrap_or_else(|| "(no HIR node with exactly this span)".into())
}

//
// MIR DUMP
//

fn mir_dump(tcx: TyCtxt<'_>, body: LocalDefId, span: Span) {
    // Finally, grab MIR for this body 
    let mir = tcx.optimized_mir(body);
	
	// grab target span of case we're looking for  
    let target = span.source_callsite();

	// print statements if span is found in MIR body 
	// including check body terminator since that can be a function call 
	// otherwise we miss the last test case, MIR doesn't include the terminator in the BBs 
    for (bb, data) in mir.basic_blocks.iter_enumerated() {
        for stmt in &data.statements {
            if target.contains(stmt.source_info.span.source_callsite()) {
                println!("{bb:?}: {stmt:?}");
            }
        }

        let term = data.terminator();
        if target.contains(term.source_info.span.source_callsite()) {
            println!("{bb:?}: {:?}", term.kind);
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
	// we're cheating: turn off MIR optimization to preserve source location match 
	// without this option we can't associate most cases with their MIR 
	args.push("-Zmir-opt-level=0".into());	 
    compiler_entrypoint(&args, &mut MyDriver::default());
}
