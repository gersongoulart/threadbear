import { Then } from '@cucumber/cucumber';
import type { ThreadbearWorld } from '../support/world.ts';

type WebRuntimeInfo = { state: string; words: string; implementation?: string; engine: string };
export const webRuntime = (d: unknown) => (d as { webRuntime?: WebRuntimeInfo | null }).webRuntime;

Then('the web runtime draws a page with no window', async function (this: ThreadbearWorld) {
  const out = JSON.parse(await this.app.do({ cmd: 'webRuntime', do: 'smoke', wait: 90 }, 120)) as { ok: boolean; width: number; height: number };
  if (!out.ok || out.width < 100 || out.height < 20) throw new Error(`The page's picture was ${JSON.stringify(out)}`);
});

Then('Settings says the web runtime is {string}', async function (this: ThreadbearWorld, words: string) {
  await this.until(`Settings saying the web runtime is "${words}"`, (d) => (d as { settingsWindow?: { webRuntime?: string } | null }).settingsWindow?.webRuntime === words);
});
