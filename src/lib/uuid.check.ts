// Run: node src/lib/uuid.check.ts
import assert from "node:assert/strict";
import { uuidv7 } from "./uuid.ts";

const id = uuidv7(0x0192_3456_789a);
assert.match(id, /^01923456-789a-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
assert.ok(uuidv7(1) < uuidv7(2), "sorts by time");
assert.notEqual(uuidv7(1), uuidv7(1));
console.log("uuid ok");
