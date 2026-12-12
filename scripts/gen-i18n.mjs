// Regenerates data/i18n/<lang>.json from Orbit's i18n.ts (the source of truth for interface strings).
// Usage: node --experimental-strip-types scripts/gen-i18n.mjs <path to i18n.ts copy as .mts>
import { writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const m = await import(pathToFileURL(process.argv[2]).href);
for (const lang of ["fr", "es", "de", "ar"]) {
  writeFileSync(`data/i18n/${lang}.json`, JSON.stringify(m.tableFor(lang)));
  console.log(lang, m.tableFor(lang).exact.length, "exact", m.tableFor(lang).patterns.length, "patterns");
}
