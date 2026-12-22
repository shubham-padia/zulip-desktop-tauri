// The pages to log in or sign up are a part of the server's website. Its header
// and footer lead away from the organization, and the app has no address bar to
// come back with. Before Zulip 7.0, the footer had a class instead of an ID.
const STYLES = `
    .portico-wrap > .header,
    .portico-container > #footer,
    .portico-container > .footer {
        display: none;
    }
`;

export function hide_website_navigation(): void {
    // The page's rules about styles don't apply to this kind of style sheet.
    const style_sheet = new CSSStyleSheet();
    style_sheet.replaceSync(STYLES);
    document.adoptedStyleSheets.push(style_sheet);
}
