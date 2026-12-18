# Protocol notes

`slsk-proto` encodes and decodes Soulseek messages. It opens no sockets; `slsk-core` hands it bytes and sends the bytes it returns.

Soulseek has no official specification. We follow the [Nicotine+ protocol document](https://nicotine-plus.org/doc/SLSKPROTOCOL.html), which its authors built by watching the official clients. Where that document is silent or unclear, we copy what Nicotine+ does in its code, and a test pins the choice. Those choices are listed under [Decisions](#decisions).

## Modules

| Module | Contents |
|---|---|
| `wire` | `Writer` and `Reader` for the primitive types: integers, booleans, strings, byte blobs, lists |
| `frame` | Splitting a byte stream into messages, and the reverse |
| `types` | Structures several messages share: `FileEntry`, `SharedFolder`, `UserStats`, `UserStatus`, `ConnectionType` |
| `server` | `ToServer` and `FromServer`, the messages on the server connection |
| `peer_init` | `PeerInit`, the first message on any direct connection between peers |
| `peer` | `PeerMessage`, used on `P` connections for searches, browsing and transfer negotiation |
| `file` | The token and offset exchanged at the start of an `F` connection, before raw file data |
| `distributed` | `DistributedMessage`, used on `D` connections to pass searches between clients |
| `compress` | zlib for the three peer messages that carry file lists |
| `login` | The login hash and the version numbers we send |

Every message type implements the `Message` trait, so the same code that `slsk-core` uses to decode a message can encode it. The integration tests rely on this: a fake server in the tests speaks the same types as the client.

## Framing

A message is a `u32` length, then the message code, then the payload. The length counts the code and the payload, not the length field itself. The code is a `u32` on server and `P` connections and a `u8` on peer-init and `D` connections. `F` connections have no framing at all.

`take_frame` refuses any length above 256 MiB with `FrameError::TooLarge` before reading further, so a broken peer can't make us allocate gigabytes (test: `rejects_oversized_frame`).

## Decisions

**String encoding.** The reference doesn't name one. We write UTF-8. When reading, we try UTF-8 and fall back to Latin-1 if the bytes aren't valid UTF-8, because older Windows clients send Latin-1 file names. Test: `latin1_string_falls_back`.

**IP addresses.** IPs arrive as a little-endian `u32` whose numeric value is the address, so the bytes `1 0 0 127` mean `127.0.0.1`. Nicotine+ reverses the four bytes before converting them. Test: `peer_address_ip_golden`.

**What zlib covers.** For `SharedFileList` (5), `SearchResponse` (9) and `FolderContentsResponse` (37), everything after the message code is compressed, as the reference describes for each of them. The length and code stay uncompressed. Test: `search_response_payload_is_compressed`.

**Limits on compressed messages.** A decoded file entry takes several times its wire size in memory, so the inflated size is capped per message type: 8 MiB for search responses, 32 MiB for folder contents and 128 MiB for a full shared file list. Any peer can send a search response without being asked, which is why that cap is the smallest. Tests: `oversized_search_response_is_rejected`, `large_but_plausible_search_response_is_accepted`, `inflate_rejects_bomb`.

**Embedded messages (code 93).** The reference types the wrapped message as `bytes`, which would mean a length prefix. Nicotine+ reads one `u8` code and treats the rest of the payload as the message, with no length prefix. We do the same. Test: `embedded_search_decodes`.

**Obfuscated port in `GetPeerAddress` (3).** The reference gives this field as a `u16` here, though the same field is a `u32` in `ConnectToPeer` (18). We follow the reference as written. Test: `roundtrip_every_from_server_variant`.

**Missing trailing fields.** Older clients and servers leave out fields at the end of some messages: the private-file block in search results, the upload permission in user info, the obfuscation fields in `ConnectToPeer`, and the private-room sections of the room list. These decode to empty or default values. Tests: `search_response_without_private_block`, `user_info_without_permission`.

**Unknown codes.** A message code we don't model decodes to an `Unknown` variant holding the raw payload, and encodes back to the same bytes. The server sends many messages we don't use, and one of them must not end the session. Test: `unknown_server_code_is_preserved`.

**Distributed search identifier.** A distributed search starts with the constant 49. We write 49 and reject anything else when reading, as the reference says. Test: `search_rejects_wrong_identifier`.

**Login version.** We send major version 177 and minor version 1. The reference reserves 177 for experimental clients; we use it so we don't claim to be another client. We'll ask the Nicotine+ maintainers for a number of our own before a public release. The login hash is the lowercase hex MD5 of the username followed by the password. Test: `login_hash_matches_md5`.
