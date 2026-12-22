// @ts-check

// The rules of zulip/zulip, without what is only for its own old code.
/** @type {import("stylelint").Config} */
export default {
    extends: ["stylelint-config-standard"],
    rules: {
        // zulip/zulip doesn't follow these either.
        "comment-empty-line-before": null,
        "declaration-empty-line-before": null,
        "no-descending-specificity": null,

        // Limit language features
        "color-no-hex": true,
        "color-named": "never",
        "declaration-property-value-disallowed-list": {
            // thin/medium/thick is under-specified, please use pixels
            "/^(border(-top|-right|-bottom|-left)?|outline)(-width)?$/": [
                /\b(thin|medium|thick)\b/,
            ],
            // no quotation marks around grid-area; use
            // `grid-area: my_area`, not `grid-area: "my_area"`
            "grid-area": [/".*"/],
        },
        "function-disallowed-list": [
            // We use hsl instead of rgb
            "rgb",
        ],

        // The app's own pages have no external resources
        "function-url-no-scheme-relative": true,
        "function-url-scheme-allowed-list": [
            "data", // Allow data URLs
        ],
    },
};
