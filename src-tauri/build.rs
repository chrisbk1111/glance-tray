//! 이름과 앱 ID는 tauri.conf.json과 extension/manifest.json에서만 정한다. 코드는 여기서 넘겨준 값을 쓴다(lib.rs의 APP_NAME 등).
fn main() {
    let read = |file: &str| -> serde_json::Value {
        println!("cargo:rerun-if-changed={file}");
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    };
    let (conf, extension) = (read("tauri.conf.json"), read("../extension/manifest.json"));
    for (name, value) in [
        ("APP_NAME", &conf["productName"]),
        ("APP_ID", &conf["identifier"]),
        ("APP_PAGE", &conf["bundle"]["homepage"]),
        ("GECKO_ID", &extension["browser_specific_settings"]["gecko"]["id"]),
    ] {
        println!("cargo:rustc-env={name}={}", value.as_str().unwrap_or_else(|| panic!("{name}")));
    }
    tauri_build::build()
}
