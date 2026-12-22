// @ts-check

/**
@type {import("prettier").Config}
*/
export default {
    bracketSpacing: false,
    trailingComma: "all",
    overrides: [
        {
            files: ["**/tsconfig*.json"],
            options: {
                parser: "json5",
                quoteProps: "preserve",
            },
        },
    ],
};
