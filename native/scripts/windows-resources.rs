use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=../scripts/windows-resources.rs");
    // The build script runs on the host. Check the target when cross-compiling.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = env!("CARGO_PKG_VERSION");
    let numeric_version = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut icon_resource = String::new();
    let programs: &[(&str, &str, &str)] = match env!("CARGO_PKG_NAME") {
        "it-organizer-native" => {
            println!("cargo:rerun-if-changed=../../assets/app-icon/it-organizer.ico");
            let icon = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
                .join("../../assets/app-icon/it-organizer.ico");
            assert!(icon.is_file(), "Native product icon is required");
            let path = icon.to_string_lossy().replace('\\', "/");
            icon_resource = format!("1 ICON \"{path}\"\n");
            &[(
                "it-organizer-native",
                "IT-Organizer-Pro",
                "IT-Organizer Pro",
            )]
        }
        "itop-legacy-import" => &[
            (
                "itop-legacy-import",
                "itop-legacy-import",
                "IT-Organizer Pro legacy import",
            ),
            (
                "itop-key-export",
                "itop-key-export",
                "IT-Organizer Pro key export",
            ),
            (
                "itop-team-crypto",
                "itop-team-crypto",
                "IT-Organizer Pro team cryptography",
            ),
        ],
        name => panic!("Unknown Windows resource target: {name}"),
    };

    for &(binary, filename, description) in programs {
        let resource = output.join(format!("{binary}.rc"));
        let contents = format!(
            r#"{icon_resource}1 VERSIONINFO
FILEVERSION {numeric_version}
PRODUCTVERSION {numeric_version}
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "{description}\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "OriginalFilename", "{filename}.exe\0"
            VALUE "ProductName", "IT-Organizer Pro\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        );
        fs::write(&resource, contents).expect("Write Windows product resources");
        embed_resource::compile_for(&resource, [binary], embed_resource::NONE)
            .manifest_required()
            .expect("Compile Windows product resources with rc.exe or llvm-rc");
    }
}
