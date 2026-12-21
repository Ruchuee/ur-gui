use std::path::Path;

fn main() {
    let imgui = Path::new("../reference/imgui");
    assert!(
        imgui.join("imgui.h").exists(),
        "Dear ImGui is missing, run ./scripts/fetch-upstream.sh"
    );
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .opt_level(3)
        // Neither side checks anything that is only meant for debugging.
        .define("NDEBUG", None)
        .define("IMGUI_DISABLE_OBSOLETE_FUNCTIONS", None)
        .include(imgui)
        .file("src/imgui.cpp")
        .warnings(false);
    for file in [
        "imgui.cpp",
        "imgui_draw.cpp",
        "imgui_tables.cpp",
        "imgui_widgets.cpp",
    ] {
        build.file(imgui.join(file));
    }
    // Calls that are not reached refer to it.
    build.file(imgui.join("imgui_demo.cpp"));
    build.compile("imgui");
    println!("cargo::rerun-if-changed=src/imgui.cpp");
    println!("cargo::rerun-if-changed=../reference/imgui/imgui.h");
}
