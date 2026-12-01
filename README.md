# unsafe_snoop

This repository contains a rustc driver project which follows Rust's 'unsafe' through the rustc-owned compilation process. The document RustInternals_Marschalek_F008G74.pdf explains the background, and inner workings of the driver. The driver is named unsafe_snoop, an accompanying .zip-file contains the compiled driver binary, unsafe_snoop.zip. 

The driver folder contains testcases.rs, a list of test cases illustrating Rust's 'unsafe' concept. Example output of this driver when building testcases.rs can be found in Testcases_Log_11_30_2026.txt. 

To run the driver one should execute: unsafe_snoop ./testcases.rs 
