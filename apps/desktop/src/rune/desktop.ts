import * as HostProcess from "@t3tools/shared/HostProcess";
import * as NetService from "@t3tools/shared/Net";
import * as ConfigProvider from "effect/ConfigProvider";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import desktop from "../../package.json" with { type: "json" };
import * as DesktopEnvironment from "../app/DesktopEnvironment.ts";
import * as DesktopManagedPolicy from "../app/DesktopManagedPolicy.ts";
import * as DesktopNetworkInterfaces from "../backend/DesktopNetworkInterfaces.ts";
import * as DesktopServerExposure from "../backend/DesktopServerExposure.ts";
import * as DesktopAppSettings from "../settings/DesktopAppSettings.ts";
import * as DesktopCliCommand from "../app/DesktopCliCommand.ts";
import * as DesktopCliShim from "../app/DesktopCliShim.ts";
import * as DesktopWslEnvironment from "../wsl/DesktopWslEnvironment.ts";

export const prepare = Effect.fn("Armada.desktop.prepare")(function* (
  homeDirectory: string,
  appPath: string,
  t3Home: string,
  bundled: boolean,
  entryPath: string,
) {
  const env = yield* HostProcess.Environment;
  const environment = DesktopEnvironment.layer({
    dirname: import.meta.dirname,
    homeDirectory,
    appPath,
    platform: yield* HostProcess.Platform,
    processArch: yield* HostProcess.Architecture,
    appVersion: desktop.version,
    isPackaged: bundled,
    ...(bundled ? { nodeServerEntry: entryPath } : {}),
    resourcesPath: appPath,
    runningUnderArm64Translation: false,
  });
  const services = yield* Layer.build(
    Layer.merge(
      DesktopServerExposure.layer,
      DesktopCliCommand.layer.pipe(Layer.provide(DesktopWslEnvironment.layer)),
    ).pipe(
      Layer.provideMerge(
        Layer.mergeAll(
          DesktopAppSettings.layer,
          DesktopManagedPolicy.layer,
          DesktopNetworkInterfaces.layer,
        ),
      ),
      Layer.provideMerge(environment),
      Layer.provide(
        ConfigProvider.layer(
          ConfigProvider.fromEnv({
            env: {
              T3CODE_HOME: t3Home,
              T3CODE_DESKTOP_LAN_HOST: env.T3CODE_DESKTOP_LAN_HOST ?? "",
              T3CODE_DESKTOP_HTTPS_ENDPOINTS: env.T3CODE_DESKTOP_HTTPS_ENDPOINTS ?? "",
            },
          }),
        ),
      ),
    ),
  );
  const exposure = Context.get(services, DesktopServerExposure.DesktopServerExposure);
  const settings = yield* Context.get(services, DesktopAppSettings.DesktopAppSettings).load;
  const net = yield* NetService.NetService;
  const port =
    settings.serverExposureMode === "network-accessible"
      ? yield* net.findAvailablePort(3773, "0.0.0.0")
      : yield* net.reserveLoopbackPort("127.0.0.1");
  yield* exposure.configureFromSettings({ port });
  const launcher = yield* DesktopCliShim.install.pipe(Effect.provide(services));
  return { exposure, launcher, cli: Context.get(services, DesktopCliCommand.DesktopCliCommand) };
});
