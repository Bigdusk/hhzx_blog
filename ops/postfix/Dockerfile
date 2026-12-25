FROM debian:bookworm-slim

ENV DEBIAN_FRONTEND=noninteractive

RUN echo "postfix postfix/mailname string mail.example.com" | debconf-set-selections \
    && echo "postfix postfix/main_mailer_type select No configuration" | debconf-set-selections \
    && apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        jq \
        openssl \
        postfix \
        postfix-mysql \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /etc/postfix/sql /etc/postfix/tls

COPY --chmod=0755 docker-entrypoint.sh /usr/local/bin/postfix-entrypoint

EXPOSE 25

ENTRYPOINT ["/usr/local/bin/postfix-entrypoint"]
