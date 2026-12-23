// The real service worker (public/sw.js) in a page of the tests: what it does
// with a share, against the browser's own IndexedDB and form data.

type FetchHandler = (event: {
  request: Pick<Request, "url" | "method" | "mode" | "formData">;
  respondWith: (response: Promise<Response>) => void;
}) => void;

/** Posts to `/share` as the system does; answers where the worker leads. */
export async function shareToWorker(fields: {
  text?: string;
  url?: string;
  files?: File[];
}): Promise<string | null> {
  const source = await (await fetch("/sw.js")).text();
  let onFetch: FetchHandler | undefined;
  const self = {
    location,
    addEventListener: (name: string, handler: FetchHandler) => {
      if (name === "fetch") onFetch = handler;
    },
  };
  new Function("self", source)(self);
  const body = new FormData();
  for (const name of ["text", "url"] as const)
    if (fields[name] !== undefined) body.set(name, fields[name]);
  for (const file of fields.files ?? []) body.append("files", file);
  const posted = new Request("/share", { method: "POST", body });
  let answer: Promise<Response> | undefined;
  onFetch?.({
    request: {
      url: posted.url,
      method: "POST",
      mode: "navigate",
      formData: () => posted.formData(),
    },
    respondWith: (response) => {
      answer = response;
    },
  });
  const response = await answer;
  if (response?.status !== 303) return null;
  const to = new URL(response.headers.get("Location")!);
  return to.pathname + to.search;
}
