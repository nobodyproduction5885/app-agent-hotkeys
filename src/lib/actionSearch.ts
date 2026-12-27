import type { ActionSummary } from "../types";
import { normalizeSearch } from "./format";

export function searchActions(actions: ActionSummary[], query: string, agentMode: boolean): ActionSummary[] {
  const normalized = normalizeSearch(query);
  const eligible = agentMode ? actions.filter((action) => action.agent_safe) : actions;

  if (!normalized) {
    return [...eligible].sort(compareActions);
  }

  const terms = normalized.split(/\s+/);
  return eligible
    .map((action) => {
      const fields = [
        action.id,
        action.title,
        action.description ?? "",
        action.aliases.join(" "),
        action.tags.join(" "),
        action.shortcut ?? "",
        action.action_type,
      ].map(normalizeSearch);
      const exactId = fields[0] === normalized;
      const prefixId = fields[0]?.startsWith(normalized) ?? false;
      const everyTerm = terms.every((term) => fields.some((field) => field.includes(term)));
      const score = exactId ? 100 : prefixId ? 50 : everyTerm ? 10 : 0;
      return { action, score };
    })
    .filter((entry) => entry.score > 0)
    .sort((a, b) => b.score - a.score || compareActions(a.action, b.action))
    .map((entry) => entry.action);
}

function compareActions(a: ActionSummary, b: ActionSummary): number {
  return a.id.localeCompare(b.id);
}
