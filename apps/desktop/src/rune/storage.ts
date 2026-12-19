import { TokenStore } from "@t3tools/client-runtime/authorization";
import { CredentialStore, ProfileStore } from "@t3tools/client-runtime/connection";
import {
  ConnectionCatalogDocument,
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
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as SynchronizedRef from "effect/SynchronizedRef";
import * as Identity from "./identity.ts";
import { makeThreadCache } from "./threadCache.ts";

const profile = Schema.fromJsonString(
  Schema.Struct({
    version: Schema.Literal(1),
    catalog: ConnectionCatalogDocument,
    key: Identity.DeviceKey,
  }),
);
const decode = Schema.decodeUnknownEffect(profile);
const encode = Schema.encodeEffect(profile);

const restore = Effect.fn("Armada.storage.restore")(function* (
  initial: string | undefined,
  output: Queue.Enqueue<object>,
) {
  if (initial !== undefined && initial !== "null") {
    const loaded = yield* decode(initial).pipe(
      Effect.flatMap(({ catalog, key }) =>
        Identity.load(key).pipe(Effect.map((signer) => ({ catalog, key, signer, persist: true }))),
      ),
      Effect.option,
    );
    if (Option.isSome(loaded)) return loaded.value;
    yield* Queue.offer(output, { type: "storageUnavailable" });
  }
  const key = yield* Identity.generate;
  return {
    catalog: EMPTY_CONNECTION_CATALOG_DOCUMENT,
    key,
    signer: yield* Identity.load(key),
    persist: initial === "null",
  };
});

export const layer = (initial: string | undefined, output: Queue.Enqueue<object>) =>
  Layer.unwrap(
    Effect.gen(function* () {
      const restored = yield* restore(initial, output);
      const catalog = yield* SynchronizedRef.make(restored.catalog);
      const read = SynchronizedRef.get(catalog);
      // Only a native window accepts credentials, via its private pipe. Never overwrite a newer or unreadable catalog.
      const update = (change: (doc: ConnectionCatalogDocument) => ConnectionCatalogDocument) =>
        SynchronizedRef.updateEffect(
          catalog,
          Effect.fn("Armada.storage.update")(function* (current) {
            const next = change(current);
            if (restored.persist && current !== next) {
              yield* encode({ version: 1, catalog: next, key: restored.key }).pipe(
                Effect.matchEffect({
                  onFailure: () => Queue.offer(output, { type: "storageUnavailable" }),
                  onSuccess: (document) =>
                    Queue.offer(output, { type: "saveConnections", document }),
                }),
              );
            }
            return next;
          }),
        );
      return Layer.mergeAll(
        restored.signer,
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
              update((doc) => registerConnectionInCatalog(doc, registration, routes)),
          ),
          setRoutes: Effect.fn("Persistence.ConnectionRegistrationStore.setRoutes")((id, routes) =>
            update((doc) => setRoutesInCatalog(doc, id, routes)),
          ),
          remove: Effect.fn("Persistence.ConnectionRegistrationStore.remove")((id, options) =>
            update((doc) => removeConnectionFromCatalog(doc, id, options)),
          ),
          setEnabled: Effect.fn("Persistence.ConnectionRegistrationStore.setEnabled")(
            (id, enabled) => update((doc) => setConnectionEnabledInCatalog(doc, id, enabled)),
          ),
          forgetRemoved: update(forgetRemovedConnectionsInCatalog),
          setPinned: Effect.fn("Persistence.ConnectionRegistrationStore.setPinned")((id, pinned) =>
            update((doc) => setConnectionPinnedInCatalog(doc, id, pinned)),
          ),
          setLastConnectedRoute: Effect.fn(
            "Persistence.ConnectionRegistrationStore.setLastConnectedRoute",
          )((id, route) => update((doc) => setLastConnectedRouteInCatalog(doc, id, route))),
        }),
        Layer.succeed(ProfileStore.ConnectionProfileStore, {
          get: Effect.fn("ProfileStore.ConnectionProfileStore.get")((id) =>
            Effect.map(read, (doc) =>
              Option.fromUndefinedOr(doc.profiles.find((profile) => profile.connectionId === id)),
            ),
          ),
          put: Effect.fn("ProfileStore.ConnectionProfileStore.put")((profile) =>
            update((doc) => ({
              ...doc,
              profiles: replaceCatalogValue(doc.profiles, (p) => p.connectionId, profile),
            })),
          ),
          remove: Effect.fn("ProfileStore.ConnectionProfileStore.remove")((id) =>
            update((doc) => ({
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
              update((doc) => ({
                ...doc,
                credentials: replaceCatalogValue(doc.credentials, (c) => c.connectionId, {
                  connectionId,
                  credential,
                }),
              })),
          ),
          remove: Effect.fn("CredentialStore.ConnectionCredentialStore.remove")((id) =>
            update((doc) => ({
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
            update((doc) => putRemoteDpopTokenInCatalog(doc, token)),
          ),
          remove: Effect.fn("TokenStore.RemoteDpopAccessTokenStore.remove")((id) =>
            update((doc) => ({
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
          ...makeThreadCache(),
          loadServerConfig: Effect.fn("Persistence.EnvironmentCacheStore.loadServerConfig")(
            () => Effect.succeedNone,
          ),
          saveServerConfig: Effect.fn("Persistence.EnvironmentCacheStore.saveServerConfig")(
            () => Effect.void,
          ),
          loadVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.loadVcsRefs")(
            () => Effect.succeedNone,
          ),
          saveVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.saveVcsRefs")(
            () => Effect.void,
          ),
          removeVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.removeVcsRefs")(
            () => Effect.void,
          ),
          clearVcsRefs: Effect.fn("Persistence.EnvironmentCacheStore.clearVcsRefs")(
            () => Effect.void,
          ),
        }),
      );
    }),
  );
