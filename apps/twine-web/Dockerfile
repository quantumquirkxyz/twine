FROM node:22-alpine AS builder
WORKDIR /app
COPY apps/twine-web/package*.json ./
RUN npm ci --no-audit --no-fund
COPY apps/twine-web/ ./
ARG VITE_SOLANA_RPC_URL=http://localhost:8899
ARG VITE_TWINE_PROGRAM_ID=Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b
ARG VITE_TWINE_API_URL=http://localhost:3000
ENV VITE_SOLANA_RPC_URL=${VITE_SOLANA_RPC_URL}
ENV VITE_TWINE_PROGRAM_ID=${VITE_TWINE_PROGRAM_ID}
ENV VITE_TWINE_API_URL=${VITE_TWINE_API_URL}
RUN npm run build

FROM nginx:1.31-alpine
COPY --from=builder /app/dist /usr/share/nginx/html
EXPOSE 80
