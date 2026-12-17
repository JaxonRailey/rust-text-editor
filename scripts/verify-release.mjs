// Checks a Tauri (minisign) signature against the public key in tauri.conf.json.
// Usage: node scripts/verify-release.mjs <installer>
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const file = process.argv[2];
const conf = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url)));
// Both values are a base64 minisign file; its second line holds the binary data.
const data = (text) => Buffer.from(Buffer.from(text, "base64").toString().split("\n")[1], "base64");

const key = data(conf.plugins.updater.pubkey);
const signature = data(readFileSync(`${file}.sig`, "utf8").trim());
const publicKey = createPublicKey({
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]),
  format: "der",
  type: "spki",
});
const content = readFileSync(file);
// "ED" signs the BLAKE2b hash of the file, "Ed" the file itself.
const signed =
  signature.subarray(0, 2).toString() === "ED" ? createHash("blake2b512").update(content).digest() : content;
const valid =
  key.subarray(2, 10).equals(signature.subarray(2, 10)) &&
  verify(null, signed, publicKey, signature.subarray(10));
console.log(valid ? "Firma valida." : "FIRMA NON VALIDA.");
process.exit(valid ? 0 : 1);
