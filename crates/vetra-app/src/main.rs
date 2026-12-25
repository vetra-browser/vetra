fn main() {
    let code = vetra::run_vetra(std::ptr::null_mut());
    if code != 0 {
        std::process::exit(code);
    }
}
