import { useCallback, useEffect, useMemo, useState } from "react";
import type { FormEvent } from "react";
import { sha256 } from "@noble/hashes/sha256";
import { Buffer } from "buffer";
import bs58 from "bs58";
import { PublicKey, SystemProgram, Transaction, TransactionInstruction } from "@solana/web3.js";
import { useConnection, useWallet } from "@solana/wallet-adapter-react";
import { WalletMultiButton } from "@solana/wallet-adapter-react-ui";

const DEFAULT_PROGRAM_ID = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";
const PROGRAM_ID = new PublicKey(import.meta.env.VITE_TWINE_PROGRAM_ID ?? DEFAULT_PROGRAM_ID);
const API_URL = (import.meta.env.VITE_TWINE_API_URL ?? "http://127.0.0.1:3000").replace(/\/$/, "");
const U64_MAX = (1n << 64n) - 1n;
const I64_MIN = -(1n << 63n);
const I64_MAX = (1n << 63n) - 1n;

type Product = { address: string; sku: string; name: string; price_minor: string; stock: string };
type Movement = { signature: string; event_ordinal: number; slot: number; event_type: string; sku: string | null; actor_wallet: string | null; quantity_delta: string | null; resulting_stock: string | null; reason_code: string | null; external_reference: string | null };
type Page<T> = { total: number; limit: number; offset: number; items: T[] };
type Role = "owner" | "manager";
type IndexerStatus = { observed_slot: number; last_reconciled_slot: number; last_indexed_slot: number; indexing_lag_slots: number; event_projection_mismatches: number; healthy: boolean };

function encodeString(value: string): Buffer {
  const bytes = Buffer.from(value, "utf8");
  const length = Buffer.alloc(4);
  length.writeUInt32LE(bytes.length);
  return Buffer.concat([length, bytes]);
}
function encodeU64(value: bigint): Buffer { const bytes = Buffer.alloc(8); bytes.writeBigUInt64LE(value); return bytes; }
function encodeI64(value: bigint): Buffer { const bytes = Buffer.alloc(8); bytes.writeBigInt64LE(value); return bytes; }
function formatInteger(value: string): string { return BigInt(value).toLocaleString(); }
function instruction(name: string, keys: { pubkey: PublicKey; isSigner: boolean; isWritable: boolean }[], args: Buffer[] = []) {
  const discriminator = Buffer.from(sha256(new TextEncoder().encode("global:" + name)).slice(0, 8));
  return new TransactionInstruction({ programId: PROGRAM_ID, keys, data: Buffer.concat([discriminator, ...args]) });
}
function deriveStore(owner: PublicKey): PublicKey { return PublicKey.findProgramAddressSync([Buffer.from("store"), owner.toBuffer()], PROGRAM_ID)[0]; }
function deriveProduct(store: PublicKey, sku: string): PublicKey { return PublicKey.findProgramAddressSync([Buffer.from("product"), store.toBuffer(), Buffer.from(sku, "utf8")], PROGRAM_ID)[0]; }
async function api<T>(path: string, token: string): Promise<T> {
  const response = await fetch(API_URL + path, { headers: { Authorization: "Bearer " + token } });
  const body = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(body.error ?? "API request failed (" + response.status + ")");
  return body as T;
}

export default function App() {
  const { connection } = useConnection();
  const { publicKey, connected, signMessage, sendTransaction } = useWallet();
  const [token, setToken] = useState("");
  const [storeAddress, setStoreAddress] = useState("");
  const [storeInput, setStoreInput] = useState("");
  const [storeReady, setStoreReady] = useState<boolean | null>(null);
  const [storeExists, setStoreExists] = useState<boolean | null>(null);
  const [role, setRole] = useState<Role | null>(null);
  const [products, setProducts] = useState<Product[]>([]);
  const [productTotal, setProductTotal] = useState(0);
  const [productOffset, setProductOffset] = useState(0);
  const [movements, setMovements] = useState<Movement[]>([]);
  const [movementTotal, setMovementTotal] = useState(0);
  const [movementOffset, setMovementOffset] = useState(0);
  const [indexerStatus, setIndexerStatus] = useState<IndexerStatus | null>(null);
  const [report, setReport] = useState<{ product_count: number; total_units: string; total_valuation_minor: string } | null>(null);
  const [sku, setSku] = useState("");
  const [stockSku, setStockSku] = useState("");
  const [name, setName] = useState("");
  const [price, setPrice] = useState("100");
  const [delta, setDelta] = useState("1");
  const [reason, setReason] = useState("purchase");
  const [externalReference, setExternalReference] = useState("");
  const [managerAddress, setManagerAddress] = useState("");
  const [updateSku, setUpdateSku] = useState("");
  const [updateName, setUpdateName] = useState("");
  const [updatePrice, setUpdatePrice] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("Connect a wallet to begin.");
  const [error, setError] = useState("");
  const store = useMemo(() => storeAddress ? new PublicKey(storeAddress) : null, [storeAddress]);

  const refresh = useCallback(async (activeToken: string, activeStore: string, nextProductOffset = 0, nextMovementOffset = 0) => {
    const [productPage, movementPage, inventoryReport, indexerHealth] = await Promise.all([
      api<Page<Product>>("/v1/stores/" + activeStore + "/products?limit=100&offset=" + nextProductOffset, activeToken),
      api<Page<Movement>>("/v1/stores/" + activeStore + "/movements?limit=100&offset=" + nextMovementOffset, activeToken),
      api<{ product_count: number; total_units: string; total_valuation_minor: string }>("/v1/stores/" + activeStore + "/report", activeToken),
      api<IndexerStatus>("/v1/stores/" + activeStore + "/indexing-status", activeToken).catch(() => null),
    ]);
    setProducts(productPage.items); setProductTotal(productPage.total); setProductOffset(productPage.offset);\n    setMovements(movementPage.items); setMovementTotal(movementPage.total); setMovementOffset(movementPage.offset);\n    setReport(inventoryReport); setIndexerStatus(indexerHealth);
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function authenticate() {
      if (!publicKey || !connected) {
        setToken(""); setStoreAddress(""); setStoreInput(""); setStoreReady(null); setStoreExists(null); setRole(null);
        setProducts([]); setProductTotal(0); setProductOffset(0); setMovements([]); setMovementTotal(0); setMovementOffset(0); setReport(null); setIndexerStatus(null); setStatus("Connect a wallet to begin.");
        return;
      }
      if (!signMessage) { setError("The connected wallet does not support message signing."); return; }
      setBusy(true); setError(""); setStatus("Requesting wallet authentication challenge...");
      try {
        const wallet = publicKey.toBase58();
        const challengeResponse = await fetch(API_URL + "/v1/auth/challenge", {
          method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ wallet }),
        });
        const challenge = await challengeResponse.json();
        if (!challengeResponse.ok) throw new Error(challenge.error ?? "Could not request challenge");
        const signature = await signMessage(new TextEncoder().encode(challenge.message));
        const verifyResponse = await fetch(API_URL + "/v1/auth/verify", {
          method: "POST", headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ wallet, signature: bs58.encode(signature) }),
        });
        const verified = await verifyResponse.json();
        if (!verifyResponse.ok) throw new Error(verified.error ?? "Wallet verification failed");
        if (cancelled) return;
        setToken(verified.access_token);
        const address = deriveStore(publicKey).toBase58();
        setStoreAddress(address);
        setStoreInput(address);
        const account = await connection.getAccountInfo(deriveStore(publicKey), "confirmed");
        if (cancelled) return;
        setStoreExists(Boolean(account));
        setStoreReady(false);
        if (account) {
          const authorization = await api<{ role: Role }>("/v1/stores/" + address + "/authorization", verified.access_token);
          setRole(authorization.role);
          setStoreReady(true);
          await refresh(verified.access_token, address);
          setStatus("Wallet authenticated. Current inventory is loaded from Solana; history is indexed asynchronously.");
        } else {
          setRole(null); setStatus("Wallet authenticated. Initialize your Store PDA to begin.");
        }
      } catch (cause) {
        if (!cancelled) { setError(cause instanceof Error ? cause.message : "Authentication failed"); setStatus("Authentication failed."); }
      } finally { if (!cancelled) setBusy(false); }
    }
    void authenticate();
    return () => { cancelled = true; };
  }, [publicKey, connected, signMessage, connection, refresh]);

  async function submitInstruction(ix: TransactionInstruction, successMessage: string) {
    if (!publicKey) throw new Error("Connect a wallet first");
    setBusy(true); setError(""); setStatus("Awaiting wallet signature...");
    try {
      const latest = await connection.getLatestBlockhash("confirmed");
      const transaction = new Transaction({ feePayer: publicKey, recentBlockhash: latest.blockhash }).add(ix);
      const signature = await sendTransaction(transaction, connection);
      setStatus("Transaction submitted: " + signature);
      const confirmation = await connection.confirmTransaction({ signature, ...latest }, "confirmed");
      if (confirmation.value.err) throw new Error("On-chain transaction failed: " + JSON.stringify(confirmation.value.err));
      setStatus(successMessage + " Confirmed. Waiting for the indexer projection...");
      if (token && storeAddress) { try { await refresh(token, storeAddress); } catch { /* Indexer may not have consumed this slot yet. */ } }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Transaction failed"); setStatus("Transaction failed."); throw cause;
    } finally { setBusy(false); }
  }

  async function initializeStore() {
    if (!publicKey) return;
    const address = deriveStore(publicKey);
    setStoreAddress(address.toBase58());
    setStoreInput(address.toBase58());
    await submitInstruction(instruction("initialize_store", [
      { pubkey: address, isSigner: false, isWritable: true },
      { pubkey: publicKey, isSigner: true, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ]), "Store initialized.");
    setStoreReady(true); setStoreExists(true); setRole("owner");
    if (token) await refresh(token, address.toBase58());
  }

  async function loadStore(event: FormEvent) {
    event.preventDefault();
    if (!publicKey || !token) return;
    setBusy(true); setError("");
    try {
      const selected = new PublicKey(storeInput.trim());
      setStoreAddress(selected.toBase58());
      setStoreReady(false);
      setRole(null);
      const account = await connection.getAccountInfo(selected, "confirmed");
      setStoreExists(Boolean(account));
      if (!account) {
        throw new Error("No Store account exists at the supplied address.");
      }
      const authorization = await api<{ role: Role }>("/v1/stores/" + selected.toBase58() + "/authorization", token);
      setStoreReady(true);
      setRole(authorization.role);
      await refresh(token, selected.toBase58());
      setStatus("Store loaded. Current state is read from Solana.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not load Store");
    } finally { setBusy(false); }
  }

  function normalizedSku(value: string): string {
    const normalized = value.trim().toUpperCase();
    if (!normalized || normalized !== value || normalized !== value.toUpperCase()) throw new Error("SKU must already be trimmed and uppercase.");
    if (new TextEncoder().encode(normalized).length > 32) throw new Error("SKU exceeds 32 UTF-8 bytes.");
    return normalized;
  }

  async function registerProduct(event: FormEvent) {
    event.preventDefault();
    if (!store || !publicKey) return;
    try {
      const productSku = normalizedSku(sku); const cleanName = name.trim(); const amount = BigInt(price);
      if (!cleanName || new TextEncoder().encode(cleanName).length > 64) throw new Error("Product name must contain 1–64 UTF-8 bytes.");
      if (amount <= 0n || amount > U64_MAX) throw new Error("Price must be a positive u64 amount in minor units.");
      const product = deriveProduct(store, productSku);
      await submitInstruction(instruction("create_product", [
        { pubkey: store, isSigner: false, isWritable: false }, { pubkey: product, isSigner: false, isWritable: true },
        { pubkey: publicKey, isSigner: true, isWritable: true }, { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
      ], [encodeString(productSku), encodeString(cleanName), encodeU64(amount)]), "Product registered.");
      setSku(""); setName(""); if (token) await refresh(token, store.toBase58());
    } catch (cause) { setError(cause instanceof Error ? cause.message : "Product registration failed"); }
  }

  async function adjustStock(event: FormEvent) {
    event.preventDefault();
    if (!store || !publicKey) return;
    try {
      const productSku = normalizedSku(stockSku); const amount = BigInt(delta);
      if (amount === 0n || amount < I64_MIN || amount > I64_MAX) throw new Error("Stock delta must be a non-zero i64.");
      const reasonCode: Record<string, number> = { purchase: 1, sale: 2, return: 3, damage: 4, "transfer-in": 5, "transfer-out": 6, correction: 7 };
      if (!(reason in reasonCode)) throw new Error("Select a supported movement reason.");
      const positive = ["purchase", "return", "transfer-in", "correction"].includes(reason);
      if (reason !== "correction" && ((positive && amount < 0n) || (!positive && amount > 0n))) throw new Error("The selected reason does not match the delta direction.");
      const reference = externalReference.trim();
      if (reference && new TextEncoder().encode(reference).length > 64) throw new Error("External reference exceeds 64 UTF-8 bytes.");
      const product = deriveProduct(store, productSku);
      const option = reference ? Buffer.concat([Buffer.from([1]), encodeString(reference)]) : Buffer.from([0]);
      await submitInstruction(instruction("adjust_stock", [
        { pubkey: store, isSigner: false, isWritable: false }, { pubkey: product, isSigner: false, isWritable: true },
        { pubkey: publicKey, isSigner: true, isWritable: false },
      ], [encodeI64(amount), Buffer.from([reasonCode[reason]]), option]), "Stock movement recorded.");
      setExternalReference(""); if (token) await refresh(token, store.toBase58());
    } catch (cause) { setError(cause instanceof Error ? cause.message : "Stock adjustment failed"); }
  }

  async function updateProduct(event: FormEvent) {
    event.preventDefault();
    if (!store || !publicKey) return;
    try {
      const productSku = normalizedSku(updateSku); const cleanName = updateName.trim(); const amount = BigInt(updatePrice);
      if (!cleanName || new TextEncoder().encode(cleanName).length > 64) throw new Error("Product name must contain 1–64 UTF-8 bytes.");
      if (amount <= 0n || amount > U64_MAX) throw new Error("Price must be a positive u64 amount.");
      const product = deriveProduct(store, productSku);
      await submitInstruction(instruction("update_product", [
        { pubkey: store, isSigner: false, isWritable: false }, { pubkey: product, isSigner: false, isWritable: true },
        { pubkey: publicKey, isSigner: true, isWritable: false },
      ], [encodeString(cleanName), encodeU64(amount)]), "Product updated.");
      if (token) await refresh(token, store.toBase58());
    } catch (cause) { setError(cause instanceof Error ? cause.message : "Product update failed"); }
  }

  async function deleteProduct(productSku: string) {
    if (!store || !publicKey) return;
    try {
      const product = deriveProduct(store, productSku);
      await submitInstruction(instruction("delete_product", [
        { pubkey: store, isSigner: false, isWritable: false }, { pubkey: product, isSigner: false, isWritable: true },
        { pubkey: publicKey, isSigner: true, isWritable: true },
      ]), "Product deleted.");
      if (token) await refresh(token, store.toBase58());
    } catch (cause) { setError(cause instanceof Error ? cause.message : "Product deletion failed"); }
  }

  async function changeManager(add: boolean) {
    if (!store || !publicKey) return;
    try {
      const manager = new PublicKey(managerAddress.trim());
      await submitInstruction(instruction(add ? "add_manager" : "remove_manager", [
        { pubkey: store, isSigner: false, isWritable: true }, { pubkey: publicKey, isSigner: true, isWritable: false },
      ], [manager.toBuffer()]), add ? "Manager added." : "Manager removed.");
      setManagerAddress("");
      if (token) {
        const authorization = await api<{ role: Role }>("/v1/stores/" + store.toBase58() + "/authorization", token);
        setRole(authorization.role); await refresh(token, store.toBase58());
      }
    } catch (cause) { setError(cause instanceof Error ? cause.message : "Manager update failed"); }
  }

  return <main className="shell">
    <header className="topbar"><div><div className="brand">TWINE<span> / INVENTORY</span></div><p>On-chain inventory control and audit history</p></div><WalletMultiButton /></header>
    <section className="hero"><div><span className="eyebrow">SOLANA INVENTORY WORKSPACE</span><h1>Inventory, with verifiable state.</h1><p>Current product and stock state is read from Solana. Historical movements are served by the confirmed-event indexer.</p></div><div className="connection"><span className={connected ? "dot online" : "dot"} />{connected ? "Wallet connected" : "Wallet disconnected"}<small>{storeAddress || "No Store PDA"}</small></div></section>
    {status && <div className="status">{status}</div>}{error && <div className="error">{error}</div>}
    {connected && token && <section className="panel store-selector"><div className="section-head"><div><h2>Store workspace</h2><p>Owners can use their derived Store PDA. Managers can paste the Store PDA shared by its owner.</p></div></div><form onSubmit={loadStore}><label>Store PDA address<input value={storeInput} onChange={event => setStoreInput(event.target.value)} placeholder="Base58 Store PDA" required /></label><button disabled={busy}>Load Store</button></form></section>}
    {connected && publicKey && storeExists === false && storeAddress === deriveStore(publicKey).toBase58() && <section className="panel"><h2>Initialize Store</h2><p>This wallet does not have a Store PDA yet. Initialization is signed by your wallet.</p><button disabled={busy || !token} onClick={() => void initializeStore()}>Initialize Store</button></section>}
    {connected && storeReady && token && <>
      <section className="metrics">
        <div className="metric"><span>Products</span><strong>{report?.product_count ?? products.length}</strong></div>
        <div className="metric"><span>Units in stock</span><strong>{report ? formatInteger(report.total_units) : "—"}</strong></div>
        <div className="metric"><span>Inventory valuation</span><strong>{report ? formatInteger(report.total_valuation_minor) : "—"}</strong><small>minor currency units</small></div>
        <div className="metric"><span>Store role</span><strong>{role ?? "—"}</strong></div>
      </section>
      <section className="panel"><div className="section-head"><div><h2>Product catalog</h2><p>Authoritative product data from the Store's Product PDAs.</p></div><span className="pill">{productTotal} total · {productTotal === 0 ? "0 shown" : (productOffset + 1) + "–" + Math.min(productOffset + products.length, productTotal) + " shown"}</span></div>
        <div className="table-wrap"><table><thead><tr><th>SKU</th><th>Product</th><th>Unit price</th><th>Stock</th><th>Actions</th></tr></thead><tbody>
          {products.map(product => <tr key={product.address}><td className="mono">{product.sku}</td><td>{product.name}</td><td>{formatInteger(product.price_minor)}</td><td>{formatInteger(product.stock)}</td><td><button className="quiet" disabled={busy || BigInt(product.stock) !== 0n} onClick={() => void deleteProduct(product.sku)}>Delete</button></td></tr>)}
          {products.length === 0 && <tr><td colSpan={5} className="empty">No products registered.</td></tr>}
        </tbody></table></div>
        <div className="button-row pagination">
          <button className="secondary" disabled={busy || productOffset === 0} onClick={() => void refresh(token, storeAddress, Math.max(0, productOffset - 100), movementOffset)}>Previous products</button>
          <button className="secondary" disabled={busy || productOffset + products.length >= productTotal} onClick={() => void refresh(token, storeAddress, productOffset + 100, movementOffset)}>Next products</button>
        </div>
      </section>
      <div className="forms-grid">
        <section className="panel"><h2>Register product</h2><form onSubmit={registerProduct}>
          <label>SKU<input value={sku} onChange={e => setSku(e.target.value)} placeholder="SKU-001" required /></label>
          <label>Name<input value={name} onChange={e => setName(e.target.value)} placeholder="Product name" required /></label>
          <label>Price (minor units)<input inputMode="numeric" value={price} onChange={e => setPrice(e.target.value)} required /></label><button disabled={busy}>Register product</button>
        </form></section>
        <section className="panel"><h2>Adjust stock</h2><form onSubmit={adjustStock}>
          <label>SKU<input value={stockSku} onChange={e => setStockSku(e.target.value)} placeholder="SKU-001" required /></label>
          <label>Signed quantity delta<input value={delta} onChange={e => setDelta(e.target.value)} placeholder="5 or -2" required /></label>
          <label>Reason<select value={reason} onChange={e => setReason(e.target.value)}><option value="purchase">Purchase (+)</option><option value="sale">Sale (−)</option><option value="return">Return (+)</option><option value="damage">Damage (−)</option><option value="transfer-in">Transfer in (+)</option><option value="transfer-out">Transfer out (−)</option><option value="correction">Correction (±)</option></select></label>
          <label>External reference (optional)<input value={externalReference} onChange={e => setExternalReference(e.target.value)} placeholder="PO-2026-001" /></label><button disabled={busy}>Record movement</button>
        </form></section>
        <section className="panel"><h2>Update product</h2><form onSubmit={updateProduct}>
          <label>SKU<input value={updateSku} onChange={e => setUpdateSku(e.target.value)} placeholder="SKU-001" required /></label>
          <label>New name<input value={updateName} onChange={e => setUpdateName(e.target.value)} required /></label>
          <label>New price (minor units)<input inputMode="numeric" value={updatePrice} onChange={e => setUpdatePrice(e.target.value)} required /></label><button disabled={busy}>Update product</button>
        </form></section>
        {role === "owner" && <section className="panel"><h2>Store managers</h2><form onSubmit={e => { e.preventDefault(); void changeManager(true); }}>
          <label>Manager wallet address<input value={managerAddress} onChange={e => setManagerAddress(e.target.value)} placeholder="Base58 public key" required /></label>
          <div className="button-row"><button disabled={busy}>Add manager</button><button className="secondary" type="button" disabled={busy || !managerAddress} onClick={() => void changeManager(false)}>Remove manager</button></div>
        </form><small>Owner-only action. Membership is checked by the Anchor program.</small></section>}
      </div>
      <section className="panel"><div className="section-head"><div><h2>Movement history</h2><p>{movementTotal} total · {movementTotal === 0 ? "0 shown" : (movementOffset + 1) + "–" + Math.min(movementOffset + movements.length, movementTotal) + " shown"}. Confirmed events from PostgreSQL. {indexerStatus ? "Indexed slot " + indexerStatus.last_indexed_slot + " · lag " + indexerStatus.indexing_lag_slots + " slots · stock mismatches " + indexerStatus.event_projection_mismatches : "Indexer status is not available yet."}</p></div><button className="secondary" disabled={busy} onClick={() => void refresh(token, storeAddress, productOffset, movementOffset)}>Refresh</button></div>
        <div className="table-wrap"><table><thead><tr><th>Slot</th><th>SKU</th><th>Event</th><th>Delta</th><th>Stock after</th><th>Reason</th><th>Actor</th><th>Reference</th></tr></thead><tbody>
          {movements.map((movement, index) => <tr key={movement.signature + ":" + movement.event_ordinal + ":" + index}><td>{movement.slot}</td><td className="mono">{movement.sku ?? "—"}</td><td>{movement.event_type}</td><td>{movement.quantity_delta ?? "—"}</td><td>{movement.resulting_stock ?? "—"}</td><td>{movement.reason_code ?? "—"}</td><td className="mono">{movement.actor_wallet ? movement.actor_wallet.slice(0, 8) + "…" : "—"}</td><td>{movement.external_reference ?? "—"}</td></tr>)}
          {movements.length === 0 && <tr><td colSpan={8} className="empty">No indexed movements yet.</td></tr>}
        </tbody></table></div>
        <div className="button-row pagination">
          <button className="secondary" disabled={busy || movementOffset === 0} onClick={() => void refresh(token, storeAddress, productOffset, Math.max(0, movementOffset - 100))}>Previous movements</button>
          <button className="secondary" disabled={busy || movementOffset + movements.length >= movementTotal} onClick={() => void refresh(token, storeAddress, productOffset, movementOffset + 100)}>Next movements</button>
        </div>
      </section>
    </>}
    <footer>Twine · Solana accounts are authoritative · PostgreSQL is a rebuildable read model</footer>
  </main>;
}
