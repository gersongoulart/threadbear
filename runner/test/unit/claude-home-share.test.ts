// Local extra Claude logins share CLAUDE.md, skills/ and projects/<slug>/memory/
// with ~/.claude (claude-home-share.ts), without touching files a login owns.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { newlyLeftOut, pluginStorePaths, sameClaudeHome, sharedPlugins, shareClaudeHome } from '../../src/claude-home-share.ts';
import { homeSlug } from '../../src/memory-sync.ts';

function tmp(): string {
  return fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'tb-claude-share-')));
}

test('shareClaudeHome links CLAUDE.md, skills/ and matching project memory without clobbering own files', () => {
  const root = tmp();
  const main = path.join(root, '.claude');
  const extra = path.join(root, 'accounts', 'claude-1');
  const cwd = path.join(root, 'work', 'repo');
  const slug = homeSlug(cwd);
  fs.mkdirSync(path.join(main, 'skills', 'demo'), { recursive: true });
  fs.mkdirSync(path.join(main, 'projects', slug, 'memory'), { recursive: true });
  fs.mkdirSync(extra, { recursive: true });
  fs.mkdirSync(cwd, { recursive: true });
  fs.writeFileSync(path.join(main, 'CLAUDE.md'), '# Global rules\n');
  fs.writeFileSync(path.join(main, 'projects', slug, 'memory', 'MEMORY.md'), '- Repo memory\n');

  const first = shareClaudeHome(main, extra, { cwd });
  assert.equal(first.changes.length, 3);
  assert.equal(fs.lstatSync(path.join(extra, 'CLAUDE.md')).isSymbolicLink(), true);
  assert.equal(fs.lstatSync(path.join(extra, 'skills', 'demo')).isSymbolicLink(), true);
  assert.equal(fs.lstatSync(path.join(extra, 'projects', slug, 'memory')).isSymbolicLink(), true);
  assert.match(fs.readFileSync(path.join(extra, 'projects', slug, 'memory', 'MEMORY.md'), 'utf8'), /Repo memory/);

  // Idempotent on second call.
  const second = shareClaudeHome(main, extra, { cwd });
  assert.deepEqual(second.changes, []);

  // Same home is a no-op.
  assert.equal(sameClaudeHome(main, main), true);
  assert.deepEqual(shareClaudeHome(main, main, { cwd }).changes, []);

  // Never replaces a real file owned by the extra login.
  const extra2 = path.join(root, 'accounts', 'claude-2');
  fs.mkdirSync(extra2, { recursive: true });
  fs.writeFileSync(path.join(extra2, 'CLAUDE.md'), '# Own rules\n');
  const own = shareClaudeHome(main, extra2, { cwd });
  assert.equal(fs.lstatSync(path.join(extra2, 'CLAUDE.md')).isSymbolicLink(), false);
  assert.equal(fs.readFileSync(path.join(extra2, 'CLAUDE.md'), 'utf8'), '# Own rules\n');
  assert.ok(own.skipped.some((s) => s.includes('CLAUDE.md')));

  // Removes dangling link when target is deleted from main.
  fs.rmSync(path.join(main, 'CLAUDE.md'));
  const cleaned = shareClaudeHome(main, extra, { cwd });
  assert.ok(cleaned.changes.some((c) => c.includes('removed')));
  assert.equal(fs.existsSync(path.join(extra, 'CLAUDE.md')), false);
});

test('shareClaudeHome links rules/, where the memory vault writes rule topics, once ~/.claude has it', () => {
  // Codex and Neon's review, 1 Dec 2026: an extra login loaded CLAUDE.md but none of its topics.
  const root = tmp();
  const main = path.join(root, '.claude');
  const extra = path.join(root, 'accounts', 'claude-1');
  fs.mkdirSync(extra, { recursive: true });
  fs.mkdirSync(main, { recursive: true });
  shareClaudeHome(main, extra);
  assert.equal(fs.existsSync(path.join(extra, 'rules')), false, 'nothing to link yet');
  fs.mkdirSync(path.join(main, 'rules'));
  fs.writeFileSync(path.join(main, 'rules', 'typescript.md'), '- Await every promise.\n');
  shareClaudeHome(main, extra);
  assert.equal(fs.lstatSync(path.join(extra, 'rules')).isSymbolicLink(), true);
  assert.match(fs.readFileSync(path.join(extra, 'rules', 'typescript.md'), 'utf8'), /Await/);
});

// A main login and an extra one with the skills/ Claude Code makes by itself
// (account-synced skills and its bin), as claude-1 had on 18 Dec 2026.
function logins(): { root: string; main: string; extra: string; agents: string; cwd: string } {
  const root = tmp();
  const dirs = { root, main: path.join(root, '.claude'), extra: path.join(root, 'accounts', 'claude-1'), agents: path.join(root, '.agents'), cwd: path.join(root, 'repo') };
  for (const d of [path.join(dirs.main, 'skills'), path.join(dirs.extra, 'skills', 'synced', 'acct'), path.join(dirs.extra, 'skills', '.trash'), path.join(dirs.agents, 'skills'), dirs.cwd]) fs.mkdirSync(d, { recursive: true });
  return dirs;
}

function skill(dir: string, text = 'hi'): void {
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'SKILL.md'), text);
}

function json(file: string, value: unknown): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(value));
}

const isLink = (p: string) => fs.lstatSync(p, { throwIfNoEntry: false })?.isSymbolicLink() === true;

test("each skill reaches a login whose skills/ holds only Claude Code's own folders, and those stay its own", () => {
  const { main, extra, agents } = logins();
  skill(path.join(agents, 'skills', 'daily'));
  fs.symlinkSync('../../.agents/skills/daily', path.join(main, 'skills', 'daily'));
  skill(path.join(main, 'skills', 'local'));
  skill(path.join(main, 'skills', 'synced', 'main-acct'));
  shareClaudeHome(main, extra);
  assert.equal(fs.readFileSync(path.join(extra, 'skills', 'daily', 'SKILL.md'), 'utf8'), 'hi');
  assert.equal(isLink(path.join(extra, 'skills', 'local')), true);
  assert.deepEqual(fs.readdirSync(path.join(extra, 'skills', 'synced')), ['acct']);
  assert.equal(isLink(path.join(extra, 'skills', '.trash')), false);
  assert.deepEqual(shareClaudeHome(main, extra).changes, [], 'a second start only looks');

  // Added and removed later.
  skill(path.join(main, 'skills', 'new'));
  fs.unlinkSync(path.join(main, 'skills', 'daily'));
  shareClaudeHome(main, extra);
  assert.deepEqual(fs.readdirSync(path.join(extra, 'skills')).sort(), ['.trash', 'local', 'new', 'synced']);
  assert.ok(fs.existsSync(path.join(agents, 'skills', 'daily')), 'only the link goes');
});

test("a skill the login has itself, or links elsewhere, is left; one linked by hand to the same folder follows the main login from then on", () => {
  const { root, main, extra, agents } = logins();
  for (const n of ['own', 'other', 'hand']) {
    skill(path.join(agents, 'skills', n), 'main');
    fs.symlinkSync(path.join(agents, 'skills', n), path.join(main, 'skills', n));
  }
  skill(path.join(extra, 'skills', 'own'), 'mine');
  skill(path.join(root, 'elsewhere'), 'elsewhere');
  fs.symlinkSync(path.join(root, 'elsewhere'), path.join(extra, 'skills', 'other'));
  fs.symlinkSync(path.join(agents, 'skills', 'hand'), path.join(extra, 'skills', 'hand'));
  const { skipped } = shareClaudeHome(main, extra);
  assert.equal(skipped.length, 2);
  assert.equal(fs.readFileSync(path.join(extra, 'skills', 'own', 'SKILL.md'), 'utf8'), 'mine');
  assert.equal(fs.readFileSync(path.join(extra, 'skills', 'other', 'SKILL.md'), 'utf8'), 'elsewhere');
  fs.unlinkSync(path.join(main, 'skills', 'hand'));
  shareClaudeHome(main, extra);
  assert.equal(isLink(path.join(extra, 'skills', 'hand')), false);
});

test('a login whose whole skills/ is a link to the main one gets a folder of its own with a link per skill', () => {
  const { main, extra } = logins();
  skill(path.join(main, 'skills', 'demo'));
  skill(path.join(main, 'skills', 'synced', 'main-acct'));
  fs.rmSync(path.join(extra, 'skills'), { recursive: true });
  fs.symlinkSync(path.join(main, 'skills'), path.join(extra, 'skills'));
  shareClaudeHome(main, extra);
  assert.equal(isLink(path.join(extra, 'skills')), false);
  assert.deepEqual(fs.readdirSync(path.join(extra, 'skills')), ['demo']);
  assert.ok(fs.existsSync(path.join(main, 'skills', 'synced', 'main-acct', 'SKILL.md')), "the main login's is untouched");
  assert.deepEqual(fs.readdirSync(extra), ['skills'], 'nothing left over');
});

// The main login's plugins/ as `claude plugin install` leaves it.
function plugins(main: string, enabled: Record<string, boolean>, store = path.join(main, 'plugins')): void {
  json(path.join(store, 'installed_plugins.json'), { version: 2, plugins: Object.fromEntries(Object.keys(enabled).map((id) => [id, [{ scope: 'user' }]])) });
  json(path.join(main, 'settings.json'), { enabledPlugins: enabled, hooks: { secret: 'not passed on' } });
}

test("an extra login runs on the main login's plugin folder, with on and off as the main login has them", () => {
  const { main, extra, agents, cwd } = logins();
  const store = path.join(agents, 'plugins');
  plugins(main, { 'a@m': true, 'b@m': false, 'mine-off@m': true }, store);
  fs.symlinkSync(store, path.join(main, 'plugins'));
  json(path.join(extra, 'settings.json'), { enabledPlugins: { 'b@m': true, 'gone@m': true, 'mine-off@m': false } });
  const before = fs.readFileSync(path.join(extra, 'settings.json'), 'utf8');
  const shared = sharedPlugins(main, extra, { cwd });
  assert.deepEqual(shared, {
    store,
    // gone@m: uninstalled from the main login, and left on here it would be
    // downloaded again. mine-off@m: this login turned it off itself.
    enabled: { 'a@m': true, 'b@m': false, 'gone@m': false },
  });
  assert.equal(fs.readFileSync(path.join(extra, 'settings.json'), 'utf8'), before);
  assert.equal(sharedPlugins(main, main, { cwd }), undefined, 'the main login needs nothing');
});

test("a folder's own settings decide the plugins they name, as they do on the main login", () => {
  const { main, extra, cwd } = logins();
  plugins(main, { 'a@m': true, 'b@m': true, 'c@m': true });
  json(path.join(cwd, '.claude', 'settings.json'), { enabledPlugins: { 'a@m': false } });
  json(path.join(cwd, '.claude', 'settings.local.json'), { enabledPlugins: { 'b@m': false } });
  assert.deepEqual(sharedPlugins(main, extra, { cwd })?.enabled, { 'c@m': true });
  // Untrusted: the folder's files aren't read by the CLI; what's safe of
  // them comes as settings for the session, and wins there too.
  assert.deepEqual(sharedPlugins(main, extra, { cwd, untrusted: { enabledPlugins: { 'a@m': false } } })?.enabled, { 'a@m': false, 'b@m': true, 'c@m': true });
  // Home's .claude/settings.json is the main login's own, not a project's.
  assert.deepEqual(sharedPlugins(main, extra, { cwd: path.dirname(main) })?.enabled, { 'a@m': true, 'b@m': true, 'c@m': true });
});

test("a login keeps its own plugins when the main one has none, or its settings can't be read", () => {
  const { main, extra, cwd } = logins();
  assert.equal(sharedPlugins(main, extra, { cwd }), undefined, 'no plugins folder');
  plugins(main, {});
  assert.equal(sharedPlugins(main, extra, { cwd }), undefined, 'none installed');
  plugins(main, { 'a@m': true });
  fs.writeFileSync(path.join(main, 'settings.json'), '{ half');
  assert.equal(sharedPlugins(main, extra, { cwd }), undefined, 'being written');
});

test('a plugin only an extra login has on is said once; one the main login used to have is not', () => {
  const { main, extra } = logins();
  plugins(main, { 'a@m': true, 'b@m': true });
  json(path.join(extra, 'settings.json'), { enabledPlugins: { 'a@m': true, 'b@m': true, 'solo@m': true } });
  assert.deepEqual(newlyLeftOut(main, extra), ['solo@m']);
  assert.deepEqual(newlyLeftOut(main, extra), []);
  plugins(main, { 'a@m': true });
  assert.deepEqual(newlyLeftOut(main, extra), [], 'b@m was uninstalled on purpose');
});

test('the plugin folder is named by its real place and by the link to it', () => {
  const { main, agents } = logins();
  const store = path.join(agents, 'plugins');
  fs.mkdirSync(store);
  fs.symlinkSync(store, path.join(main, 'plugins'));
  assert.deepEqual(pluginStorePaths(main), [store, path.join(main, 'plugins')]);
  assert.deepEqual(pluginStorePaths(path.join(main, 'none')), []);
});
