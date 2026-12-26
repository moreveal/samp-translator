# Incoming chat wrapping

## Evidence from the 2.0 development checkpoint

The R3-1 storage fixture in `client::tests::chat_storage_boundaries` exercises the shared 252-byte record reader. The timestamp occupies bytes 0 through 3. The prefix occupies a separate 28-byte field. The reader copies the body from bytes 32 through 175 up to the first zero. With a full prefix, 143, 144 and 145 ASCII input bytes produce 143, 144 and 144 body bytes. In-band color tags consume storage. Missing bytes cannot be reconstructed.

This test measures the record parser. The final font observer in `native/display/chat.cpp` declines a nonterminated 144-byte source. Neither measurement establishes how the client decides visual line length or whether a prefix, a timestamp or a color tag counts toward 144. The R1, R3-1, R5 and DL client profiles have no verified visual counting rule. The DX9 preview reserves one fixed row per entry. It does not measure native scrolling, font changes or another renderer's ownership.

## Decision

SAMP-15 was declined. The client controls chat wrapping. The standalone planner remains a library experiment and has no player setting or release acceptance requirement.
