/**
 * Colours the browser chrome takes, mirrored from the CSS tokens in
 * `globals.css`.
 *
 * Duplicated on purpose: the manifest and the viewport hint are read by the
 * browser before any stylesheet loads, so they cannot come from a CSS variable.
 * The values are the light and dark `--background` and nothing else, and the
 * pair is the one thing here that has to be kept in step by hand.
 */
export const APP_BACKGROUND = "#fbfbfc"
export const APP_BACKGROUND_DARK = "#12141a"
