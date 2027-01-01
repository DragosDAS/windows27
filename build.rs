// RivaTuner citeste aceasta variabila exportata din exe si nu mai deseneaza / nu mai agata nimic in procesul nostru.
fn main() { println!("cargo:rustc-link-arg-bins=/EXPORT:RTSSHooksCompatibility,DATA"); }
