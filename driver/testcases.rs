#![allow(dead_code, unused_variables, unused_assignments)]

use std::ffi::c_char;

// An unsafe function
unsafe fn read_raw(p: *const i32) -> i32 {
    // the body of an unsafe fn is not automatically an unsafe context
    unsafe { *p }
}

// A mutable static, every read or write needs unsafe
static mut COUNTER: u32 = 0;

// Foreign C declarations, unsafe extern
#[cfg(unix)]
unsafe extern "C" {
    static environ: *const *const c_char; // foreign static
    fn labs(x: i64) -> i64; // foreign function
}

// A union, all fields share the same memory, read is unsafe
#[derive(Clone, Copy)]
union IntOrFloat {
    i: u32,
    f: f32,
}

// A function that requires a CPU feature
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn needs_avx2() -> u32 {
    2
}

// unsafe operation in unsafe function 
unsafe fn double_raw(p: *const i32) -> i32 {
    unsafe { *p * 2 }
}

// unsafe trait and impl
unsafe trait MyTrait {}
unsafe impl MyTrait for u32 {}

fn main() {
    let x: i32 = 42;
    let p: *const i32 = &x; // a raw pointer
    let a = unsafe { *p }; // deref of a raw pointer, unsafe

    // calling an unsafe fn by name 
    let b = unsafe { read_raw(p) };

    // calling through an unsafe function pointer 
    let fp: unsafe fn(*const i32) -> i32 = read_raw;
    let c = unsafe { fp(p) };

    // calling a foreign (FFI) function
    #[cfg(unix)]
    let d = unsafe { labs(-5) };

    // an unsafe method of vec
    let v = vec![10, 20, 30];
    let e = unsafe { *v.get_unchecked(1) }; // no bounds check

	unsafe {
        COUNTER += 1; // write a mutable static declared earlier
    }
    let f = unsafe { COUNTER }; // read mutable static

	// Read extern static is unsafe
    #[cfg(unix)]
    let env_ptr = unsafe { environ };

	#[allow(unused_mut)]
    let mut u = IntOrFloat { i: 1 }; // constructing a union
    let bits = unsafe { u.f }; // reading a field, unsafe

    // reading through a pattern, also unsafe
    let g = unsafe {
        let IntOrFloat { i } = u;
        i
    };

    // inline assembly is always unsafe
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    unsafe {
        std::arch::asm!("nop");
    }

	// main() doesn't enable avx2, so this call needs unsafe
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        let k = unsafe { needs_avx2() };
    }

    // external write
    unsafe {
        std::env::set_var("UNSAFE_DEMO", "1");
    }

	let h = unsafe { double_raw(p) };
	
	// in case dead code eliminiation wants to snatch our test cases
    println!("{a} {b} {c} {d} {e} {f} {bits} {g} {h}");
}


