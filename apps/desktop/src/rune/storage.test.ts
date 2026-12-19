import { assert, it } from "@effect/vitest";
import { DpopConnectionCredential, CredentialStore } from "@t3tools/client-runtime/connection";
import { ManagedRelay } from "@t3tools/client-runtime/relay";
import { verifyDpopProof } from "@t3tools/shared/dpop";
import * as TestClock from "effect/testing/TestClock";
import * as Digest from "effect/crypto/Digest";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import { layer } from "./storage.ts";

const cryptoLayer = Layer.mergeAll(Digest.layerWebCrypto, SecureRandom.layerWebCrypto);
const saved = Schema.decodeUnknownSync(
  Schema.Struct({ type: Schema.Literal("saveConnections"), document: Schema.String }),
);
const credential = new DpopConnectionCredential({
  accessToken: "test token",
  expiresAtEpochMs: 5_000,
});
const put = Effect.flatMap(CredentialStore.ConnectionCredentialStore, (store) =>
  store.put("paired", credential),
);

it.effect("restores a key-bound credential with the same device identity after restart", () =>
  Effect.gen(function* () {
    const output = yield* Queue.unbounded<object>();
    const original = yield* Effect.gen(function* () {
      yield* put;
      return yield* (yield* ManagedRelay.ManagedRelayDpopSigner).thumbprint;
    }).pipe(Effect.provide(layer("null", output)));
    const { document } = saved(yield* Queue.take(output));
    yield* Effect.gen(function* () {
      const store = yield* CredentialStore.ConnectionCredentialStore;
      const signer = yield* ManagedRelay.ManagedRelayDpopSigner;
      assert.deepStrictEqual(Option.getOrThrow(yield* store.get("paired")), credential);
      assert.equal(yield* signer.thumbprint, original);
      yield* TestClock.setTime(1_700_000_000_000);
      const request = { method: "GET", url: "https://example.test/api/auth/session" } as const;
      const proof = yield* signer.createProof({ ...request, accessToken: credential.accessToken });
      assert.isTrue(
        verifyDpopProof({
          ...request,
          proof,
          expectedThumbprint: original,
          expectedAccessToken: credential.accessToken,
          nowEpochSeconds: 1_700_000_000,
        }).ok,
      );
      yield* store.remove("paired");
    }).pipe(Effect.provide(layer(document, output)));
    assert.notInclude(saved(yield* Queue.take(output)).document, credential.accessToken);
  }).pipe(Effect.provide(cryptoLayer)),
);

it.effect("keeps credentials off ordinary stdout and preserves an unknown saved format", () =>
  Effect.gen(function* () {
    const output = yield* Queue.unbounded<object>();
    yield* put.pipe(Effect.provide(layer(undefined, output)));
    assert.isTrue(Option.isNone(yield* Queue.poll(output)));
    yield* put.pipe(Effect.provide(layer('{"version":42}', output)));
    assert.deepStrictEqual(yield* Queue.take(output), { type: "storageUnavailable" });
    assert.isTrue(Option.isNone(yield* Queue.poll(output)));
  }).pipe(Effect.provide(cryptoLayer)),
);
