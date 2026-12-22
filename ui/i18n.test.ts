import {expect, test} from "vitest";

import {$t} from "./i18n.ts";

const START_OF_NAME = "\u{2068}";
const END_OF_NAME = "\u{2069}";

test("a name in a sentence can't change the order of the words around it", () => {
    const message = $t({defaultMessage: "{name}, {count, number} unread"}, {name: "a", count: 3});

    expect(message).toBe(`${START_OF_NAME}a${END_OF_NAME}, 3 unread`);
});
