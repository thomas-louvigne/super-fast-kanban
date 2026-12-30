# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Mixed teams. Technical members edit the text, in the web page or later from emacs and vim. Non-technical members use only the board and may not know markdown. Both work on the same document at the same time.

## Product Purpose

A collaborative kanban written in plain markdown, encrypted on the server's disk: the board and the text are two views of the same document. Success means someone who receives a link is working on the board right away, with no account and no explanation.

## Positioning

Sharing without an account: one link per document, a generated name on arrival, live editing together. The board also remains a real text file that other applications can edit live.

## Operating Context

- Self-hosted server, tested locally for now, meant to be exposed on the internet.
- People arrive through a shared link such as `/abc1-def2-ghi3`; whoever has the link can read and edit.
- Third-party applications connect through the Yjs WebSocket protocol or the REST API.

## Capabilities and Constraints

- No login or password, ever. Names are generated, kept between visits and editable.
- Offline edits must merge when the connection returns.
- Columns are `## Heading`, cards are `- [ ] title`. Only the title is required; the indented description, subtasks (indented `- [ ]` lines) and assignees (`@name` or `@[full name]` ending the title) are optional.
- Suggested assignees are the people who opened that board, never those of other boards. A renamed person's cards follow, on each board when they next open it.
- Org-mode files are editable as text; their board is not built yet.
- Cards and columns can be edited, renamed, reordered and deleted from the board.
- Later: merging edits made to files outside the server, editor plugins, version history.

## Brand Commitments

Working name: super-fast-kanban. The interface is in English, with French, German, Spanish, Brazilian Portuguese and Simplified Chinese translations, chosen from the browser languages. New boards are created in that language. The logo is a masked wombat with a cape, rushing forward, on the purple disc and with the coral ribbon shared by Mince-mail and Orgamnesia. The interface takes its purple accent from the logo, in a day theme and a neutral grey night theme. Each browser can choose another palette: Solarized, Gruvbox, Nord or Dracula.

## Evidence on Hand

No testimonials, usage figures or customers exist. Do not invent any.

## Product Principles

1. The link is enough: nothing stands between opening it and contributing.
2. The board must be usable without knowing markdown.
3. The text stays the source of truth, readable and editable by hand.
4. Nobody loses work, even offline.
