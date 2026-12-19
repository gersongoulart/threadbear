import assert from 'node:assert/strict';
import { Then, When } from '@cucumber/cucumber';
import type { ThreadbearWorld } from '../support/world.ts';
import { okValue, type Dump, type Row } from '../support/driver.ts';
import { previewLine } from '../support/pane.ts';

// Words selected in a reply (selected-words.feature): the bar over them, and
// a copy that keeps their links. Both apps take `select-text`, which selects
// a message's words (all of a short reply's, here) and shows the bar, or
// presses one of its buttons.

/** The streamed reply's row, once its turn has finished. */
const streamed = (d: Dump): Row | undefined => {
  const done = d.transcript.rows.some((r) => r.kind === 'footer' && r.turn === 'turn_stream');
  return done ? [...d.transcript.rows].reverse().find((r) => r.kind === 'assistant' && r.turn === 'turn_stream') : undefined;
};

async function streamReply(this: ThreadbearWorld, text: string) {
  const d = await this.app.dump();
  await this.app.do({ cmd: 'mock', method: 'stream', params: { threadId: d.selection?.id, text, hz: 60 } });
  await this.until('the streamed reply, its turn finished', streamed, 20_000);
}

When('a reply saying {string} streams in', streamReply);
When('the following reply streams in', streamReply);

type Line = { text: string; x: number; y: number; w: number; h: number };

async function replyLines(world: ThreadbearWorld): Promise<Line[]> {
  const row = await world.until('the streamed reply', streamed);
  return JSON.parse(okValue(await world.app.do({ cmd: 'text-lines', row: row.id })));
}

When(/^I drag across the reply lines from "([^"]+)" through "([^"]+)"( and right-click)?$/, async function (this: ThreadbearWorld, from: string, to: string, rightClick?: string) {
  const lines = await replyLines(this);
  const first = lines.find((line) => line.text.startsWith(from));
  const last = lines.find((line) => line.text.endsWith(to));
  assert.ok(first && last, JSON.stringify(lines));
  const start = { x: first.x + 1, y: first.y + first.h / 2 };
  const end = { x: last.x + last.w - 1, y: last.y + last.h / 2 };
  await this.app.do({ cmd: 'drag-at', from: start, to: end });
  if (rightClick) await this.app.do({ cmd: 'click-at', x: last.x + 4, y: end.y, right: true });
});

When('I double-click the first word of the reply and right-click it', async function (this: ThreadbearWorld) {
  const [line] = await replyLines(this);
  const at = { cmd: 'click-at', x: line.x + 4, y: line.y + line.h / 2 };
  await this.app.do({ ...at, count: 2 });
  await this.app.do({ ...at, right: true });
});

Then('the clipboard text is exactly', async function (this: ThreadbearWorld, expected: string) {
  assert.equal(JSON.parse(okValue(await this.app.do({ cmd: 'clipboard' }))), expected);
});

async function select(world: ThreadbearWorld, words: string, action?: string): Promise<string> {
  const row = await world.until('the streamed reply', streamed);
  return world.app.do({ cmd: 'select-text', row: row.id, words, ...(action ? { action } : {}) });
}

When('I select {string} in the reply', async function (this: ThreadbearWorld, words: string) {
  this.lastAnswer = await select(this, words);
});

Then('the bar shows over the words', function (this: ThreadbearWorld) {
  assert.match(this.lastAnswer ?? '', /ok window/);
});

When('I press {string} on the bar over {string}', async function (this: ThreadbearWorld, action: string, words: string) {
  await select(this, words, action);
});

When('I press ⌘C', async function (this: ThreadbearWorld) {
  await this.app.do({ cmd: 'menu-key', key: 'c', modifiers: ['cmd'] });
});

Then('the composer starts with a quote of {string}', async function (this: ThreadbearWorld, words: string) {
  await this.until(`"> ${words}" in the composer`, (d) => d.composer.text.startsWith(`> ${words}`));
});

When('I ask the follow-up {string} in the pane', async function (this: ThreadbearWorld, question: string) {
  // Typed into the pane's box and asked, as Return does (`explain` with `ask`).
  await this.app.do({ cmd: 'explain', ask: question });
});

Then('the pane explains {string} with {string}', async function (this: ThreadbearWorld, words: string, answer: string) {
  // The Swift dump's line: "explain “words” | the answer" once it's in.
  await this.until(`an explanation of "${words}"`, (d) => previewLine(d)?.startsWith(`explain “${words}”`) && previewLine(d)?.includes(answer), 20_000);
});
