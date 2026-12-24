"""Commands that open or build a different app on each platform."""

_Choice = provider(doc = "The app a command stands for.", fields = ["app"])

def _choice_impl(ctx):
    return [_Choice(app = ctx.attr.app)]

_choice = rule(
    implementation = _choice_impl,
    attrs = {"app": attr.string(mandatory = True)},
)

def default_app(name, native_app, electron_app):
    """Runs the native app where there is one, and Canopy Electron everywhere else.

    Args:
      name: The command.
      native_app: What it runs on Apple Silicon Macs and x86-64 Linux.
      electron_app: What it runs on every other platform.
    """
    app = select({
        "//:apple_silicon_mac": native_app,
        "//:x86_64_linux": native_app,
        "//conditions:default": electron_app,
    })
    native.alias(name = name, actual = app, tags = ["manual"])
    _choice(name = name + "_choice", app = app, tags = ["manual"])

def _platforms_impl(_settings, attr):
    return {
        str(platform): {"//command_line_option:platforms": str(platform)}
        for platform in attr.platforms
    }

_platforms = transition(
    implementation = _platforms_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _default_apps_impl(ctx):
    file = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(file, json.encode({
        Label(platform).name.split("/")[-1]: {choice.label.name.removesuffix("_choice"): choice[_Choice].app for choice in choices}
        for platform, choices in ctx.split_attr.commands.items()
    }))
    return [DefaultInfo(files = depset([file]))]

default_apps = rule(
    doc = "Lists what each command runs on each platform.",
    implementation = _default_apps_impl,
    attrs = {
        "commands": attr.label_list(cfg = _platforms, providers = [_Choice]),
        "platforms": attr.string_list(),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)
