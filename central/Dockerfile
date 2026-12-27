FROM golang:1.27-alpine AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY . .
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /central .

FROM alpine:3.24
RUN apk add --no-cache ca-certificates tzdata
COPY --from=build /central /central
CMD ["/central"]
