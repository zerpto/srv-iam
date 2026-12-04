/**
 * Healthy when the backend's `/_health` and `/manifest.yaml` and the frontend's
 * `/mf/mf-manifest.json` all answer. The ports
 * are the image's environment (set by the Dockerfile, changeable at run time). The same in every
 * service.
 */
import { readFile } from "node:fs/promises";

const frontendPort =
  process.env.FRONTEND_PORT ||
  String(
    JSON.parse(await readFile(`${process.env.FEDERATION_DIR}/extension.json`, "utf8")).port,
  );

const urls = [
  `http://127.0.0.1:${process.env.PORT}/_health`,
  `http://127.0.0.1:${process.env.PORT}/manifest.yaml`,
  `http://127.0.0.1:${frontendPort}/mf/mf-manifest.json`,
];

try {
  if (!process.env.PORT) throw new Error("PORT is not set");
  await Promise.all(
    urls.map(async (url) => {
      const response = await fetch(url, { signal: AbortSignal.timeout(4000) });
      if (!response.ok) throw new Error(`${url}: ${response.status}`);
    }),
  );
} catch (error) {
  console.error(error.message);
  process.exit(1);
}
