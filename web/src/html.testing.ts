/** What static markup reads as: its text without the tags. */
export const htmlText = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
