FROM rust:1.100.1-slim-bookworm AS build
COPY burst.c /
RUN cc -std=gnu11 -Wall -Wextra -Werror -O3 -static -pthread /burst.c -o /burst
FROM scratch
COPY --from=build /burst /
ENTRYPOINT ["/burst"]
