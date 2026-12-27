import { assertDelta } from "./lib/context.mjs";

const before = { confirmationRuns: 0 };
const after = { confirmationRuns: 0 };

// Deliberately wrong: the expected-negative parent requires this child to exit nonzero.
assertDelta(before, after, "confirmationRuns", 1);
