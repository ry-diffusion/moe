FROM golang:1.27-alpine AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY . .
# There only when `scripts/central-deploy.sh` put it there.
RUN mkdir -p web
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /central .

FROM alpine:3.24
RUN apk add --no-cache ca-certificates tzdata
COPY --from=build /central /central
COPY --from=build /src/web /web
ENV MOE_WEB=/web
CMD ["/central"]
