// The report dialog is one for the whole app, drawn by `<ReportHost />`:
// a message row can scroll out of the list, and a profile is a dialog
// itself, while the report is being written.

import { create } from "zustand";

import type { ReportTarget } from "./types.ts";

export const useReportTarget = create<{ target: ReportTarget | null }>(() => ({
  target: null,
}));

export const openReport = (target: ReportTarget) =>
  useReportTarget.setState({ target });

export const closeReport = () => useReportTarget.setState({ target: null });
