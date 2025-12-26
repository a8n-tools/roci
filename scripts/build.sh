#!/bin/bash
#
# Build ROCI Docker image
#
# Usage:
#   ./scripts/build.sh          # Build with 'latest' tag
#   ./scripts/build.sh v1.0.0   # Build with specific version tag
#   ./scripts/build.sh v1.0.0 --push  # Build and push to registry
#

set -euo pipefail

# Configuration
REGISTRY="${REGISTRY:-ghcr.io}"
IMAGE_NAME="${IMAGE_NAME:-a8n-tools/roci}"
FULL_IMAGE="${REGISTRY}/${IMAGE_NAME}"

# Parse arguments
VERSION="${1:-latest}"
PUSH="${2:-}"

echo "========================================="
echo "Building ROCI Docker Image"
echo "========================================="
echo "Registry:  ${REGISTRY}"
echo "Image:     ${IMAGE_NAME}"
echo "Version:   ${VERSION}"
echo "========================================="

# Change to project root
cd "$(dirname "$0")/.."

# Build the image
echo ""
echo "Building image..."
docker build \
    --tag "${FULL_IMAGE}:${VERSION}" \
    --build-arg BUILD_DATE="$(date -u +"%Y-%m-%dT%H:%M:%SZ")" \
    --build-arg VCS_REF="$(git rev-parse --short HEAD 2>/dev/null || echo 'unknown')" \
    --build-arg VERSION="${VERSION}" \
    .

# Tag as latest if building a version tag
if [ "${VERSION}" != "latest" ]; then
    echo ""
    echo "Tagging as latest..."
    docker tag "${FULL_IMAGE}:${VERSION}" "${FULL_IMAGE}:latest"
fi

# Show image info
echo ""
echo "Built images:"
docker images "${FULL_IMAGE}" --format "table {{.Repository}}:{{.Tag}}\t{{.Size}}\t{{.CreatedAt}}"

# Push if requested
if [ "${PUSH}" = "--push" ]; then
    echo ""
    echo "Pushing images to registry..."
    docker push "${FULL_IMAGE}:${VERSION}"
    if [ "${VERSION}" != "latest" ]; then
        docker push "${FULL_IMAGE}:latest"
    fi
    echo "Push complete!"
fi

echo ""
echo "========================================="
echo "Build complete!"
echo "========================================="
echo ""
echo "Run the image:"
echo "  docker run ${FULL_IMAGE}:${VERSION} --help"
echo ""
echo "Start in server mode:"
echo "  docker run -p 8080:8080 -v /var/run/docker.sock:/var/run/docker.sock \\"
echo "    ${FULL_IMAGE}:${VERSION} server --database-url postgres://..."
echo ""
echo "Start in bootstrap mode:"
echo "  docker run -p 8888:8888 -v /var/run/docker.sock:/var/run/docker.sock \\"
echo "    ${FULL_IMAGE}:${VERSION} bootstrap"
echo ""
echo "Start in agent mode:"
echo "  docker run -v /var/run/docker.sock:/var/run/docker.sock \\"
echo "    ${FULL_IMAGE}:${VERSION} agent --server-url ws://server:8080/ws/agent --volume-base /data"
echo ""
