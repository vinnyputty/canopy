"""Run native build scripts with the Rust distribution for the Bazel host."""

load("@rules_shell//shell:sh_binary.bzl", "sh_binary")

def cargo_script(name, script, args = [], data = [], visibility = None):
    sh_binary(
        name = name,
        srcs = ["with-cargo.sh"],
        args = ["$(rootpath @canopy_rust//:cargo)", "$(rootpath %s)" % script] + args,
        data = data + [
            script,
            "@canopy_rust//:cargo",
            "@canopy_rust//:rustc",
            "@canopy_rust//:rustc_lib",
            "@canopy_rust//:rustdoc",
        ] + select({
            "@platforms//os:linux": ["@canopy_rust//:rust_std-x86_64-unknown-linux-gnu"],
            "//conditions:default": ["@canopy_rust//:rust_std-aarch64-apple-darwin"],
        }),
        visibility = visibility,
    )
