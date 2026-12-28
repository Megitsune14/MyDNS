import { readdir, readFile, writeFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";

const assets = new URL("../dist/assets/", import.meta.url);
for (const name of await readdir(assets)) {
  if (!/\.(js|css)$/.test(name)) continue;
  const content = await readFile(new URL(name, assets));
  const compressed = gzipSync(content, { level: 9 });
  if (compressed.length < content.length) {
    await writeFile(new URL(`${name}.gz`, assets), compressed);
  }
}
