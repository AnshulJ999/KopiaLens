// Writes a smaller copy (.br) beside every text file in some folders, for the gateway to send: node pack.mjs <folder>...
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";

let [before, after] = [0, 0];
for (const folder of process.argv.slice(2)) {
  for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !/\.(js|css|json|html|svg|webmanifest)$/.test(entry.name)) continue;
    const file = join(entry.parentPath, entry.name);
    const text = readFileSync(file);
    if (text.length < 1200) continue;
    const small = brotliCompressSync(text, { params: { [constants.BROTLI_PARAM_SIZE_HINT]: text.length } });
    writeFileSync(`${file}.br`, small);
    before += text.length;
    after += small.length;
  }
}
console.log(`${(before / 1e6).toFixed(2)} MB became ${(after / 1e6).toFixed(2)} MB`);
