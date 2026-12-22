#!/usr/bin/env python3
"""Writes Armada.xcodeproj from the Swift files in Armada/ and the built core in Generated/.

No Xcode project generator is installed, and a hand-merged project.pbxproj conflicts on every
added file, so the project is generated. Object ids are hashes of their names, so the output is
the same every run.
"""

import hashlib
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent
BUNDLE_ID = "com.jakacos.armada.ios"
DEPLOYMENT_TARGET = "18.0"


def oid(*parts: str) -> str:
    return hashlib.sha1("/".join(parts).encode()).hexdigest()[:24].upper()


def quote(value: str) -> str:
    if value and all(c.isalnum() or c in "._/$" for c in value):
        return value
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def render(value, indent=2) -> str:
    pad = "\t" * indent
    if isinstance(value, dict):
        inner = "".join(f"{pad}\t{quote(k)} = {render(v, indent + 1)};\n" for k, v in value.items())
        return "{\n" + inner + pad + "}"
    if isinstance(value, list):
        inner = "".join(f"{pad}\t{render(v, indent + 1)},\n" for v in value)
        return "(\n" + inner + pad + ")"
    return quote(str(value))


def main() -> None:
    sources = sorted(p.name for p in (ROOT / "Armada").glob("*.swift"))
    generated = ["armada_core.swift"]
    objects: dict[str, dict] = {}

    def add(key: str, body: dict) -> str:
        objects[key] = body
        return key

    source_refs, source_builds = [], []
    for group, names in (("Armada", sources), ("Generated", generated)):
        for name in names:
            ref = add(oid("ref", group, name), {
                "isa": "PBXFileReference", "lastKnownFileType": "sourcecode.swift",
                "path": name, "sourceTree": "<group>",
            })
            source_refs.append((group, ref))
            source_builds.append(add(oid("build", group, name), {"isa": "PBXBuildFile", "fileRef": ref}))

    assets_ref = add(oid("ref", "Assets"), {
        "isa": "PBXFileReference", "lastKnownFileType": "folder.assetcatalog",
        "path": "Assets.xcassets", "sourceTree": "<group>",
    })
    assets_build = add(oid("build", "Assets"), {"isa": "PBXBuildFile", "fileRef": assets_ref})
    framework_ref = add(oid("ref", "ArmadaCore.xcframework"), {
        "isa": "PBXFileReference", "lastKnownFileType": "wrapper.xcframework",
        "path": "ArmadaCore.xcframework", "sourceTree": "<group>",
    })
    framework_build = add(oid("build", "ArmadaCore.xcframework"), {"isa": "PBXBuildFile", "fileRef": framework_ref})
    product_ref = add(oid("ref", "product"), {
        "isa": "PBXFileReference", "explicitFileType": "wrapper.application",
        "includeInIndex": "0", "path": "Armada.app", "sourceTree": "BUILT_PRODUCTS_DIR",
    })

    app_group = add(oid("group", "Armada"), {
        "isa": "PBXGroup",
        "children": [ref for group, ref in source_refs if group == "Armada"] + [assets_ref],
        "path": "Armada", "sourceTree": "<group>",
    })
    generated_group = add(oid("group", "Generated"), {
        "isa": "PBXGroup",
        "children": [ref for group, ref in source_refs if group == "Generated"] + [framework_ref],
        "path": "Generated", "sourceTree": "<group>",
    })
    products_group = add(oid("group", "Products"), {
        "isa": "PBXGroup", "children": [product_ref], "name": "Products", "sourceTree": "<group>",
    })
    main_group = add(oid("group", "main"), {
        "isa": "PBXGroup", "children": [app_group, generated_group, products_group], "sourceTree": "<group>",
    })

    sources_phase = add(oid("phase", "sources"), {
        "isa": "PBXSourcesBuildPhase", "buildActionMask": "2147483647",
        "files": source_builds, "runOnlyForDeploymentPostprocessing": "0",
    })
    frameworks_phase = add(oid("phase", "frameworks"), {
        "isa": "PBXFrameworksBuildPhase", "buildActionMask": "2147483647",
        "files": [framework_build], "runOnlyForDeploymentPostprocessing": "0",
    })
    resources_phase = add(oid("phase", "resources"), {
        "isa": "PBXResourcesBuildPhase", "buildActionMask": "2147483647",
        "files": [assets_build], "runOnlyForDeploymentPostprocessing": "0",
    })

    common = {
        "ALWAYS_SEARCH_USER_PATHS": "NO",
        "CLANG_ENABLE_MODULES": "YES",
        "IPHONEOS_DEPLOYMENT_TARGET": DEPLOYMENT_TARGET,
        "SDKROOT": "iphoneos",
        "SWIFT_VERSION": "5.0",
        "ENABLE_USER_SCRIPT_SANDBOXING": "YES",
    }
    target_settings = {
        "ASSETCATALOG_COMPILER_APPICON_NAME": "AppIcon",
        "ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME": "AccentColor",
        "CODE_SIGN_STYLE": "Automatic",
        "CURRENT_PROJECT_VERSION": "1",
        "MARKETING_VERSION": "0.1",
        "GENERATE_INFOPLIST_FILE": "YES",
        "INFOPLIST_FILE": "Armada/Info.plist",
        "INFOPLIST_KEY_CFBundleDisplayName": "Armada",
        "INFOPLIST_KEY_UIApplicationSceneManifest_Generation": "YES",
        "INFOPLIST_KEY_UILaunchScreen_Generation": "YES",
        "INFOPLIST_KEY_UISupportedInterfaceOrientations": "UIInterfaceOrientationPortrait",
        "INFOPLIST_KEY_NSLocalNetworkUsageDescription": "Armada connects to your T3 Code server on your network.",
        "LD_RUNPATH_SEARCH_PATHS": "$(inherited) @executable_path/Frameworks",
        "OTHER_LDFLAGS": "$(inherited) -framework Security -framework SystemConfiguration",
        "PRODUCT_BUNDLE_IDENTIFIER": BUNDLE_ID,
        "PRODUCT_NAME": "Armada",
        "SUPPORTED_PLATFORMS": "iphoneos iphonesimulator",
        "SUPPORTS_MACCATALYST": "NO",
        "TARGETED_DEVICE_FAMILY": "1",
    }

    def configs(owner: str, settings: dict) -> str:
        refs = []
        for name in ("Debug", "Release"):
            extra = {"SWIFT_OPTIMIZATION_LEVEL": "-Onone", "DEBUG_INFORMATION_FORMAT": "dwarf"} if name == "Debug" else {
                "SWIFT_OPTIMIZATION_LEVEL": "-O", "SWIFT_COMPILATION_MODE": "wholemodule",
            }
            refs.append(add(oid("config", owner, name), {
                "isa": "XCBuildConfiguration", "buildSettings": {**settings, **extra}, "name": name,
            }))
        return add(oid("configs", owner), {
            "isa": "XCConfigurationList", "buildConfigurations": refs,
            "defaultConfigurationIsVisible": "0", "defaultConfigurationName": "Release",
        })

    target = add(oid("target", "Armada"), {
        "isa": "PBXNativeTarget",
        "buildConfigurationList": configs("target", target_settings),
        "buildPhases": [sources_phase, frameworks_phase, resources_phase],
        "buildRules": [], "dependencies": [], "name": "Armada",
        "productName": "Armada", "productReference": product_ref,
        "productType": "com.apple.product-type.application",
    })
    project = add(oid("project"), {
        "isa": "PBXProject",
        "attributes": {"BuildIndependentTargetsInParallel": "1", "LastUpgradeCheck": "2600"},
        "buildConfigurationList": configs("project", common),
        "compatibilityVersion": "Xcode 14.0", "developmentRegion": "en",
        "hasScannedForEncodings": "0", "knownRegions": ["en", "Base"],
        "mainGroup": main_group, "productRefGroup": products_group,
        "projectDirPath": "", "projectRoot": "", "targets": [target],
    })

    body = "".join(f"\t\t{key} = {render(value)};\n" for key, value in sorted(objects.items()))
    text = (
        "// !$*UTF8*$!\n{\n\tarchiveVersion = 1;\n\tclasses = {\n\t};\n\tobjectVersion = 56;\n"
        f"\tobjects = {{\n{body}\t}};\n\trootObject = {project};\n}}\n"
    )
    out = ROOT / "Armada.xcodeproj"
    out.mkdir(exist_ok=True)
    (out / "project.pbxproj").write_text(text)
    print(f"wrote {out / 'project.pbxproj'} with {len(sources)} sources")


if __name__ == "__main__":
    main()
