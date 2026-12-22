#!/usr/bin/env node
// Moves ~/.claude's skills and plugins into ~/.agents, leaving links. Only shows the plan without --apply.
import os from 'node:os';
import path from 'node:path';
import { moveToAgents } from '../src/agents-folder.ts';

const args = process.argv.slice(2);
if (args.some((a) => a !== '--apply')) {
  console.error('Usage: node runner/scripts/move-to-agents.ts [--apply]');
  process.exit(2);
}
const apply = args.includes('--apply');
const { moved, left } = moveToAgents(path.join(os.homedir(), '.claude'), path.join(os.homedir(), '.agents'), { apply });
for (const m of moved) console.log(`${apply ? 'Moved' : 'Would move'} ${m}`);
for (const l of left) console.log(`Left ${l}`);
if (!moved.length && !left.length) console.log('Nothing to move: everything is in ~/.agents already.');
else if (!apply && moved.length) console.log('Nothing has changed yet. Run it again with --apply to move them.');
if (left.length) process.exitCode = 1;
