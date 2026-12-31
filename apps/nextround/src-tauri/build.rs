fn main() {
    // UIKit and AppKit share no panels or power APIs, so each platform has its own native sources.
    let ios = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios");
    let (sources, frameworks): (&[&str], &[&str]) = if ios {
        (
            &[
                "native/ios/alerts.m",
                "native/ios/documents.m",
                "native/ios/media.m",
                "native/sync.m",
            ],
            &[
                "AVFoundation",
                "CloudKit",
                "Foundation",
                "UIKit",
                "UniformTypeIdentifiers",
                "UserNotifications",
            ],
        )
    } else {
        (
            &[
                "native/media.m",
                "native/history_export.m",
                "native/workout_files.m",
                "native/spotify.m",
                "native/sync.m",
            ],
            &[
                "AVFoundation",
                "CloudKit",
                "IOKit",
                "AppKit",
                "UniformTypeIdentifiers",
            ],
        )
    };
    cc::Build::new()
        .files(sources)
        .flag("-fobjc-arc")
        .compile("nextround_media");
    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    for framework in frameworks {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    tauri_build::build()
}
