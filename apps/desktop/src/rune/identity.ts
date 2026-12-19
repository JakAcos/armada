import { DpopProof } from "@t3tools/client-runtime/relay";
import { DpopPublicJwk } from "@t3tools/shared/dpopCommon";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";

export const DeviceKey = Schema.Struct({
  ...DpopPublicJwk.fields,
  d: Schema.String.check(Schema.isNonEmpty()),
});
type DeviceKey = typeof DeviceKey.Type;

const algorithm = { name: "ECDSA", namedCurve: "P-256" };
const decodeDeviceKey = Schema.decodeUnknownEffect(DeviceKey);

export const generate = Effect.tryPromise({
  try: async () => {
    const pair = await crypto.subtle.generateKey(algorithm, true, ["sign", "verify"]);
    return crypto.subtle.exportKey("jwk", pair.privateKey);
  },
  catch: () => new DpopProof.DpopProofError({ message: "Could not create a device key." }),
}).pipe(Effect.flatMap(decodeDeviceKey));

export const load = Effect.fn("Armada.identity.load")(function* (key: DeviceKey) {
  const privateKey = yield* Effect.tryPromise({
    try: () => crypto.subtle.importKey("jwk", key, algorithm, false, ["sign"]),
    catch: () => new DpopProof.DpopProofError({ message: "Could not open the device key." }),
  });
  const { kty, crv, x, y } = key;
  return DpopProof.layerSigner({
    keyStore: "desktop",
    loadOrCreateKey: Effect.succeed({
      publicJwk: { kty, crv, x, y },
      sign: (input: Uint8Array) =>
        Effect.tryPromise({
          try: async () =>
            new Uint8Array(
              await crypto.subtle.sign(
                { name: "ECDSA", hash: "SHA-256" },
                privateKey,
                new Uint8Array(input),
              ),
            ),
          catch: () => new DpopProof.DpopProofError({ message: "Could not sign the request." }),
        }),
    }),
  });
});
