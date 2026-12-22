# Release image, built by .github/workflows/release.yml from the same static
# (musl) binaries that are attached to the GitHub Release. The build context
# contains `linux/amd64/rrstdown` and `linux/arm64/rrstdown`.
FROM scratch
ARG TARGETPLATFORM
COPY ${TARGETPLATFORM}/rrstdown /usr/local/bin/rrstdown
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/rrstdown"]
