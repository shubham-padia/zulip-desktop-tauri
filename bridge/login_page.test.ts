// @vitest-environment jsdom
import {expect, test} from "vitest";

import {hide_website_navigation} from "./login_page.ts";

test.each([
    ["now", `<footer id="footer"></footer>`],
    ["before 7.0", `<div class="footer"></div>`],
])("a page to log in has no links to the website, %s", (_version, footer) => {
    document.body.innerHTML = `
        <div class="portico-container">
            <div class="portico-wrap">
                <div class="header portico-header"></div>
                <div class="app portico-page"></div>
            </div>
            ${footer}
        </div>`;

    hide_website_navigation();

    const is_hidden = (selector: string): boolean =>
        getComputedStyle(document.querySelector(selector)!).display === "none";
    expect(is_hidden(".header")).toBe(true);
    expect(is_hidden(".portico-container > :last-child")).toBe(true);
    expect(is_hidden(".portico-page")).toBe(false);
});
