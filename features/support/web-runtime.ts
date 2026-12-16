// Isolated snapshot caches and local web-panel fixtures for desktop specs.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { startSites, stopSites, type Sites } from './web-pages.ts';

const made: string[] = [];

/** Where a run's web runtimes go: THREADBEAR_WEB_RUNTIME_PARENT when it's set
 * (remote.sh sets it, to keep them off Tinker Desk's external SSD: macOS asked
 * every new build's helpers for that disk, with nobody there to answer), and
 * otherwise the temp folder. Real path, as the helpers are found from it. */
export function runtimeParent(): string {
  const parent = process.env.THREADBEAR_WEB_RUNTIME_PARENT || os.tmpdir();
  fs.mkdirSync(parent, { recursive: true });
  return fs.realpathSync(parent);
}
let shown: Sites | undefined;

export async function webRuntimeSetup(tags: string[]): Promise<'skipped' | undefined> {
  const mac = process.platform === 'darwin';
  // The GPUI app's pictures of diagrams and pages, kept on disk: a folder of
  // its own each time, or one scenario's drawing shows in the next without
  // it being drawn.
  const pictures = fs.mkdtempSync(path.join(os.tmpdir(), 'tb-spec-rich-'));
  made.push(pictures);
  process.env.THREADBEAR_RICH_CACHE_DIR = pictures;
  if (tags.includes('@web-runtime') && !mac) return 'skipped';
  if (tags.some((t) => t.startsWith('@panel.web') || t.startsWith('@panel.bar') || t.startsWith('@panel.convex'))) {
    shown = await startSites();
    process.env.THREADBEAR_CONVEX_EMBEDDED = shown.dashboard;
  } else {
    delete process.env.THREADBEAR_CONVEX_EMBEDDED;
  }
  return undefined;
}

/** The sites this scenario's panels show. */
export function sites(): Sites {
  if (!shown) throw new Error('this scenario has no sites: tag it @panel.web, @panel.bar or @panel.convex');
  return shown;
}

/** After the app's stopped: the scenario's own folder goes. */
export function webRuntimeCleanup() {
  for (const dir of made.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
  stopSites();
  shown = undefined;
}
