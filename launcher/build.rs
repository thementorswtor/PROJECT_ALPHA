//! Stamps the Windows resources: the icon (made from assets/resource_150.png), version
//! information and the application manifest.

include!("src/mark.rs");

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="ProjectAlpha.Launcher" version="0.2.5.0" processorArchitecture="amd64"/>
  <description>Project Alpha Launcher</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=src/mark.rs");
    println!("cargo:rerun-if-changed=assets/resource_150.png");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.ico");
        let logo = image::load_from_memory(&std::fs::read("assets/resource_150.png").expect("assets/resource_150.png")).expect("decoding resource_150.png");
        let pictures: Vec<(u32, Vec<u8>)> = [16u32, 24, 32, 48, 64, 128, 256]
            .iter()
            .map(|&s| (s, logo.resize_exact(s, s, image::imageops::FilterType::Lanczos3).to_rgba8().into_raw()))
            .collect();
        std::fs::write(&out, ico_from_rgba(&pictures)).expect("writing the icon");
        let version = std::env::var("CARGO_PKG_VERSION").unwrap();
        let mut res = winresource::WindowsResource::new();
        res.set_icon(out.to_str().unwrap())
            .set_manifest(MANIFEST)
            .set("ProductName", "Project Alpha")
            .set("FileDescription", "Project Alpha Launcher")
            .set("CompanyName", "Project Alpha")
            .set("InternalName", "ProjectAlpha")
            .set("OriginalFilename", "ProjectAlpha.exe")
            .set("ProductVersion", &version)
            .set("FileVersion", &version)
            .set("LegalCopyright", "Project Alpha contributors (GPL-3.0-or-later); based on VIctory-NVIDIA and ScarlettPort's launcher");
        if let Err(e) = res.compile() {
            panic!("Windows resources not embedded: {e}");
        }
    }
}
