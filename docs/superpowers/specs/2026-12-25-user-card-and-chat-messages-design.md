# User card, /me and SoulSync messages: design

Status: built in 1.4.0.

## Intent

Clicking a name in a room or chat should show who that is and what you can do with them, as in Discord. Chat should read well when others use `/me` or SoulSync, whose packed messages now show as `!SS1!eNqr…`.

## Goals

- **User card** in the desktop app and the web UI, next to a clicked name in a room's member list, a room chat or a private chat; a sheet from the bottom on phones. It shows the picture, status, privileges, profile text, shared files and folders, upload speed, slots and queue, and the rooms both are in. Actions: Message, Browse files, Add or Remove buddy, Ignore, Ban.
- Status, files and speed come from the server or the member list, so they show first. The rest comes from the user's own client; after 20 seconds without it the card says "Didn't answer", and still fills in if it arrives.
- **`/me`**: `/me waves` reads *bob waves*. Sending needs nothing: it goes out as plain text, as in Nicotine+.
- **SoulSync messages** (`!SS1!`, base64 of zlib-compressed JSON, format in SoulSync's `core/chat_codec.py`) show their text, with what they reply to. Reactions become a short line. The greetings SoulSync apps send each other are hidden and don't count as unread. Anything else Seek can't show, such as a poll, reads *Seek can't show this message*; clicking that copies the original.
- Both kinds in the desktop, web and terminal apps, for old messages too.

## Non-goals

- Sending SoulSync messages, and encryption.
- A card in the terminal app, or for names in search results and transfers.

## Must not happen

- A packed message or a profile picture uses much memory: both have size limits, and the desktop app checks a picture's dimensions before decoding it.
- Text from a message is treated as markup.
- A user who doesn't answer causes an error at the bottom of the window.
- Banning takes one click.

## Approaches

For the card: **a popover at the name** (chosen by the user), or a fixed side panel, which takes room from the chat.

For reading messages (the builder's call): **in `slsk-model`, from the stored text, whenever it's shown** (chosen), with `seekd` adding the result to the JSON for the web UI. Storing the result instead would miss old messages, and a second decoder in TypeScript could disagree with the first.
