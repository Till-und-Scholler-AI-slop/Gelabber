/** How a post is named outside its forum: "hilfe › Wie richte ich …", and one
 * without a title (GEL-276) by its channel alone. */
export const postName = (forum: string, title: string) =>
  title ? `${forum} › ${title}` : forum;
