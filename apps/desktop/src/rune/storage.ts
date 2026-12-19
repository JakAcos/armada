import { TokenStore } from "@t3tools/client-runtime/authorization";
import { CredentialStore, ProfileStore } from "@t3tools/client-runtime/connection";
import {
  EMPTY_CONNECTION_CATALOG_DOCUMENT,
  Persistence,
  forgetRemovedConnectionsInCatalog,
  lastConnectedRoutesFromCatalog,
  putRemoteDpopTokenInCatalog,
  registerConnectionInCatalog,
  removeCatalogValue,
  removeConnectionFromCatalog,
  replaceCatalogValue,
  setConnectionEnabledInCatalog,
  setConnectionPinnedInCatalog,
  setLastConnectedRouteInCatalog,
  setRoutesInCatalog,
} from "@t3tools/client-runtime/platform";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Ref from "effect/Ref";

// The local server owns the durable database. Never put its access token or thread copies on disk.
export const layer = Layer.unwrap(
  Effect.gen(function* () {
    const catalog = yield* Ref.make(EMPTY_CONNECTION_CATALOG_DOCUMENT);
    const read = Ref.get(catalog);
    return Layer.mergeAll(
      Layer.succeed(Persistence.ConnectionTargetStore, {
        list: Effect.map(read, (doc) => doc.targets),
        listDisabled: Effect.map(read, (doc) => doc.disabledEnvironmentIds),
        listRemoved: Effect.map(read, (doc) => doc.removedEnvironmentIds ?? []),
        listPinned: Effect.map(read, (doc) => doc.pinnedEnvironmentIds),
        listLastConnectedRoutes: Effect.map(read, lastConnectedRoutesFromCatalog),
      }),
      Layer.succeed(Persistence.ConnectionRegistrationStore, {
        register: Effect.fn("Persistence.ConnectionRegistrationStore.register")(
          (registration, routes) =>
            Ref.update(catalog, (doc) => registerConnectionInCatalog(doc, registration, routes)),
        ),
        setRoutes: Effect.fn("Persistence.ConnectionRegistrationStore.setRoutes")((id, routes) =>
          Ref.update(catalog, (doc) => setRoutesInCatalog(doc, id, routes)),
        ),
        remove: Effect.fn("Persistence.ConnectionRegistrationStore.remove")((id, options) =>
          Ref.update(catalog, (doc) => removeConnectionFromCatalog(doc, id, options)),
        ),
        setEnabled: Effect.fn("Persistence.ConnectionRegistrationStore.setEnabled")((id, enabled) =>
          Ref.update(catalog, (doc) => setConnectionEnabledInCatalog(doc, id, enabled)),
        ),
        forgetRemoved: Ref.update(catalog, forgetRemovedConnectionsInCatalog),
        setPinned: Effect.fn("Persistence.ConnectionRegistrationStore.setPinned")((id, pinned) =>
          Ref.update(catalog, (doc) => setConnectionPinnedInCatalog(doc, id, pinned)),
        ),
        setLastConnectedRoute: Effect.fn(
          "Persistence.ConnectionRegistrationStore.setLastConnectedRoute",
        )((id, route) =>
          Ref.update(catalog, (doc) => setLastConnectedRouteInCatalog(doc, id, route)),
        ),
      }),
      Layer.succeed(ProfileStore.ConnectionProfileStore, {
        get: Effect.fn("ProfileStore.ConnectionProfileStore.get")((id) =>
          Effect.map(read, (doc) =>
            Option.fromUndefinedOr(doc.profiles.find((profile) => profile.connectionId === id)),
          ),
        ),
        put: Effect.fn("ProfileStore.ConnectionProfileStore.put")((profile) =>
          Ref.update(catalog, (doc) => ({
            ...doc,
            profiles: replaceCatalogValue(doc.profiles, (p) => p.connectionId, profile),
          })),
        ),
        remove: Effect.fn("ProfileStore.ConnectionProfileStore.remove")((id) =>
          Ref.update(catalog, (doc) => ({
            ...doc,
            profiles: removeCatalogValue(doc.profiles, (p) => p.connectionId, id),
          })),
        ),
      }),
      Layer.succeed(CredentialStore.ConnectionCredentialStore, {
        get: Effect.fn("CredentialStore.ConnectionCredentialStore.get")((id) =>
          Effect.map(read, (doc) =>
            Option.fromUndefinedOr(
              doc.credentials.find((entry) => entry.connectionId === id)?.credential,
            ),
          ),
        ),
        put: Effect.fn("CredentialStore.ConnectionCredentialStore.put")(
          (connectionId, credential) =>
            Ref.update(catalog, (doc) => ({
              ...doc,
              credentials: replaceCatalogValue(doc.credentials, (c) => c.connectionId, {
                connectionId,
                credential,
              }),
            })),
        ),
        remove: Effect.fn("CredentialStore.ConnectionCredentialStore.remove")((id) =>
          Ref.update(catalog, (doc) => ({
            ...doc,
            credentials: removeCatalogValue(doc.credentials, (c) => c.connectionId, id),
          })),
        ),
      }),
      Layer.succeed(TokenStore.RemoteDpopAccessTokenStore, {
        get: Effect.fn("TokenStore.RemoteDpopAccessTokenStore.get")((id) =>
          Effect.map(read, (doc) =>
            Option.fromUndefinedOr(
              doc.remoteDpopTokens.find((token) => token.environmentId === id),
            ),
          ),
        ),
        put: Effect.fn("TokenStore.RemoteDpopAccessTokenStore.put")((token) =>
          Ref.update(catalog, (doc) => putRemoteDpopTokenInCatalog(doc, token)),
        ),
        remove: Effect.fn("TokenStore.RemoteDpopAccessTokenStore.remove")((id) =>
          Ref.update(catalog, (doc) => ({
            ...doc,
            remoteDpopTokens: removeCatalogValue(
              doc.remoteDpopTokens,
              (token) => token.environmentId,
              id,
            ),
          })),
        ),
      }),
      Layer.succeed(Persistence.EnvironmentCacheStore, {
        loadShell: Effect.fn("Persistence.EnvironmentCacheStore.loadShell")(
          () => Effect.succeedNone,
        ),
        saveShell: Effect.fn("Persistence.EnvironmentCacheStore.saveShell")(() => Effect.void),
        loadThread: Effect.fn("Persistence.EnvironmentCacheStore.loadThread")(
          () => Effect.succeedNone,
        ),
        saveThread: Effect.fn("Persistence.EnvironmentCacheStore.saveThread")(() => Effect.void),
        removeThread: Effect.fn("Persistence.EnvironmentCacheStore.removeThread")(
          () => Effect.void,
        ),
        loadServerConfig: Effect.fn("Persistence.EnvironmentCacheStore.loadServerConfig")(
          () => Effect.succeedNone,
        ),
        saveServerConfig: Effect.fn("Persistence.EnvironmentCacheStore.saveServerConfig")(
          () => Effect.void,
        ),
        loadVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.loadVcsRefs")(
          () => Effect.succeedNone,
        ),
        saveVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.saveVcsRefs")(() => Effect.void),
        removeVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.removeVcsRefs")(
          () => Effect.void,
        ),
        clearVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.clearVcsRefs")(
          () => Effect.void,
        ),
        clear: Effect.fn("Persistence.EnvironmentCacheStore.clear")(() => Effect.void),
      }),
    );
  }),
);
