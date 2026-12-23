/** A saved site as a person names it: its host, and its port where unusual.
 *  Native only sends exact HTTPS origins, already in ASCII. */
export const siteName = (origin: string) => origin.replace(/^https:\/\/(?:www\.)?/u, "");
