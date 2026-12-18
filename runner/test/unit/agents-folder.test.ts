// Moving ~/.claude's skills and plugins into ~/.agents (agents-folder.ts).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { moveToAgents } from '../../src/agents-folder.ts';

test('skills and plugins move to .agents with a link left behind; links, synced skills and a taken name stay', () => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'tb-agents-')));
  const claude = path.join(root, '.claude');
  const agents = path.join(root, '.agents');
  const put = (p: string, text: string) => {
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, text);
  };
  put(path.join(claude, 'plugins', 'installed_plugins.json'), 'plugins');
  put(path.join(claude, 'skills', 'mine', 'SKILL.md'), 'mine');
  put(path.join(claude, 'skills', 'taken', 'SKILL.md'), 'claude');
  put(path.join(claude, 'skills', 'synced', 'acct', 'SKILL.md'), 'synced');
  put(path.join(agents, 'skills', 'taken', 'SKILL.md'), 'agents');
  put(path.join(agents, 'skills', 'linked', 'SKILL.md'), 'linked');
  fs.symlinkSync('../../.agents/skills/linked', path.join(claude, 'skills', 'linked'));

  const plan = moveToAgents(claude, agents, { apply: false });
  assert.equal(plan.moved.length, 2);
  assert.equal(fs.existsSync(path.join(agents, 'plugins')), false, 'only looked');

  assert.deepEqual(moveToAgents(claude, agents, { apply: true }), plan);
  assert.equal(fs.readlinkSync(path.join(claude, 'plugins')), path.join(agents, 'plugins'));
  assert.equal(fs.readFileSync(path.join(claude, 'plugins', 'installed_plugins.json'), 'utf8'), 'plugins');
  assert.equal(fs.readFileSync(path.join(agents, 'skills', 'mine', 'SKILL.md'), 'utf8'), 'mine');
  assert.equal(fs.readFileSync(path.join(claude, 'skills', 'taken', 'SKILL.md'), 'utf8'), 'claude');
  assert.equal(fs.lstatSync(path.join(claude, 'skills', 'synced')).isSymbolicLink(), false);
  assert.equal(plan.left.length, 1);
  assert.deepEqual(moveToAgents(claude, agents, { apply: true }).moved, [], 'a second run has nothing to move');
});
