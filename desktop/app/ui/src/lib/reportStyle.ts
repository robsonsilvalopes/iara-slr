/**
 * Style of the report document: the same on screen, in print, and in the exported HTML (which does
 * not carry the app's CSS). Fixed colors, without the theme variables.
 */
export const REPORT_CSS = `
.report-doc {
  font-family: "Segoe UI", Arial, Helvetica, sans-serif;
  color: #1f2937;
  background: #fff;
  line-height: 1.45;
  font-size: 13px;
  max-width: 1100px;
  margin: 0 auto;
  padding: 24px 28px;
}
.report-doc h1 { font-size: 22px; margin: 0 0 4px; }
.report-doc .generated { color: #6b7280; margin: 0 0 18px; }
.report-doc h2 { font-size: 17px; margin: 26px 0 8px; padding-bottom: 4px; border-bottom: 2px solid #4472c4; }
.report-doc h3 { font-size: 14px; margin: 16px 0 6px; }
.report-doc h4 { font-size: 13px; margin: 12px 0 4px; }
.report-doc p { margin: 4px 0 8px; }
.report-doc pre { white-space: pre-wrap; font-family: inherit; margin: 4px 0 8px; }
.report-doc table { width: 100%; border-collapse: collapse; margin: 6px 0 12px; }
.report-doc th, .report-doc td { border: 1px solid #d1d5db; padding: 4px 6px; text-align: left; vertical-align: top; }
.report-doc th { background: #eef2f8; font-weight: 600; }
.report-doc td.code { white-space: nowrap; font-weight: 600; }
.report-doc .muted { color: #6b7280; }
.report-doc .badge { display: inline-block; padding: 1px 7px; border-radius: 9px; font-size: 11px; font-weight: 600; }
.report-doc .badge.in { background: #d1fae5; color: #065f46; }
.report-doc .badge.out { background: #fee2e2; color: #991b1b; }
.report-doc .badge.na { background: #e5e7eb; color: #374151; }
.report-doc .figure { margin: 8px 0 14px; }
.report-doc .figure img, .report-doc svg.sankey { display: block; width: 100%; max-width: 940px; height: auto; }
.report-doc .counts { margin: 4px 0 8px; }
.report-doc .counts strong { margin-right: 4px; }
@media print {
  .report-doc { max-width: none; padding: 0; font-size: 11px; }
  .report-doc h2 { break-after: avoid; }
  .report-doc tr, .report-doc .figure { break-inside: avoid; }
  @page { margin: 14mm; }
}
`;
