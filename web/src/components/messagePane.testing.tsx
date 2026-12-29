import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import { render } from "vitest-browser-react";

import { MessagePane } from "./MessagePane.tsx";

/** For tests: the pane of channel c1, #planung, 640 px high, for someone who
 * may write and react. `beside`: the hosts the test needs next to it. */
export const renderMessagePane = (
  props: Partial<ComponentProps<typeof MessagePane>> = {},
  {
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
    beside,
  }: { client?: QueryClient; beside?: ReactNode } = {},
) =>
  render(
    <QueryClientProvider client={client}>
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>{props.channelName ?? "planung"}</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canReact
          {...props}
        />
      </div>
      {beside}
    </QueryClientProvider>,
  );
