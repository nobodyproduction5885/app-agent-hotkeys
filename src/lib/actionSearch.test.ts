import { describe, expect, it } from "vitest";
import type { ActionSummary } from "../types";
import { searchActions } from "./actionSearch";

const actions: ActionSummary[] = [
  {
    id: "project.test",
    title: "Run tests",
    description: "Execute the unit test suite",
    action_type: "command",
    aliases: ["test", "t"],
    tags: ["validation"],
    shortcut: "Ctrl+Alt+2",
    agent_safe: true,
    confirmation_required: false,
    mode: "once",
    timeout_seconds: 300,
    program: "pnpm",
    args: ["test"],
    target: null,
    steps: [],
    success: null,
  },
  {
    id: "project.reset",
    title: "Reset local data",
    description: null,
    action_type: "command",
    aliases: [],
    tags: ["destructive"],
    shortcut: null,
    agent_safe: false,
    confirmation_required: true,
    mode: "once",
    timeout_seconds: 60,
    program: "pwsh",
    args: [],
    target: null,
    steps: [],
    success: null,
  },
];

describe("searchActions", () => {
  it("matches ids, titles, aliases, tags, and shortcuts", () => {
    expect(searchActions(actions, "project.t", false).map((a) => a.id)).toEqual(["project.test"]);
    expect(searchActions(actions, "unit suite", false).map((a) => a.id)).toEqual(["project.test"]);
    expect(searchActions(actions, "destructive", false).map((a) => a.id)).toEqual(["project.reset"]);
    expect(searchActions(actions, "ctrl alt 2", false).map((a) => a.id)).toEqual(["project.test"]);
  });

  it("filters human-only actions in agent mode", () => {
    expect(searchActions(actions, "", true).map((a) => a.id)).toEqual(["project.test"]);
  });
});
