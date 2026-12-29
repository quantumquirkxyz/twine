import { AnchorProvider, Program, setProvider } from "@anchor-lang/core";
import { BN } from "bn.js";
import { expect } from "chai";
import { Keypair, PublicKey, SystemProgram } from "@solana/web3.js";

describe("twine-program", () => {
  const provider = AnchorProvider.env();
  setProvider(provider);
  const idl: any = require("../target/idl/twine_program.json");
  const program: any = new Program(idl, provider);
  const owner = provider.wallet.publicKey;
  const [store] = PublicKey.findProgramAddressSync(
    [Buffer.from("store"), owner.toBuffer()],
    program.programId
  );

  it("enforces Store, manager, product, and stock invariants", async () => {
    await program.methods
      .initializeStore()
      .accounts({
        store,
        owner,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    const initialStore = await program.account.store.fetch(store);
    expect(initialStore.owner.equals(owner)).to.equal(true);
    expect(initialStore.managerCount).to.equal(0);

    await expectFailure(
      program.methods.addManager(owner).accounts({ store, owner }).rpc()
    );

    const managers = Array.from({ length: 16 }, () => Keypair.generate());
    for (const manager of managers) {
      await program.methods
        .addManager(manager.publicKey)
        .accounts({ store, owner })
        .rpc();
    }

    const fullStore = await program.account.store.fetch(store);
    expect(fullStore.managerCount).to.equal(16);

    await expectFailure(
      program.methods
        .addManager(Keypair.generate().publicKey)
        .accounts({ store, owner })
        .rpc()
    );

    await expectFailure(
      program.methods
        .addManager(managers[0].publicKey)
        .accounts({ store, owner })
        .rpc()
    );

    await program.methods
      .removeManager(managers[0].publicKey)
      .accounts({ store, owner })
      .rpc();
    const reducedStore = await program.account.store.fetch(store);
    expect(reducedStore.managerCount).to.equal(15);

    await expectFailure(
      program.methods
        .createProduct("lowercase", "Invalid", new BN(100))
        .accounts({
          store,
          product: deriveProduct("lowercase"),
          authority: owner,
          systemProgram: SystemProgram.programId,
        })
        .rpc()
    );

    await expectFailure(
      program.methods
        .createProduct("ITEM-1", "Widget", new BN(0))
        .accounts({
          store,
          product: deriveProduct("ITEM-1"),
          authority: owner,
          systemProgram: SystemProgram.programId,
        })
        .rpc()
    );

    const product = deriveProduct("ITEM-1");
    await program.methods
      .createProduct("ITEM-1", " Widget ", new BN(250))
      .accounts({
        store,
        product,
        authority: owner,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    const registered = await program.account.product.fetch(product);
    expect(registered.name).to.equal("Widget");
    expect(registered.price.toNumber()).to.equal(250);
    expect(registered.stock.toNumber()).to.equal(0);

    const activeManager = managers[1];
    await program.methods
      .updateProduct("Manager Edit", new BN(300))
      .accounts({ store, product, authority: activeManager.publicKey })
      .signers([activeManager])
      .rpc();

    const outsider = Keypair.generate();
    await expectFailure(
      program.methods
        .updateProduct("Unauthorized Edit", new BN(301))
        .accounts({ store, product, authority: outsider.publicKey })
        .signers([outsider])
        .rpc()
    );

    await program.methods
      .removeManager(activeManager.publicKey)
      .accounts({ store, owner })
      .rpc();
    await expectFailure(
      program.methods
        .updateProduct("Revoked Edit", new BN(302))
        .accounts({ store, product, authority: activeManager.publicKey })
        .signers([activeManager])
        .rpc()
    );

    await expectFailure(
      program.methods
        .updateProduct("Invalid", new BN(0))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .updateProduct("Widget Pro", new BN(375))
      .accounts({ store, product, authority: owner })
      .rpc();

    const updated = await program.account.product.fetch(product);
    expect(updated.name).to.equal("Widget Pro");
    expect(updated.price.toNumber()).to.equal(375);
    expect(updated.stock.toNumber()).to.equal(0);

    await expectFailure(
      program.methods
        .increaseStock(new BN(0))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .increaseStock(new BN(5))
      .accounts({ store, product, authority: owner })
      .rpc();

    await program.methods
      .adjustStock(new BN(2), { purchase: {} }, "PO-2026-001")
      .accounts({ store, product, authority: owner })
      .rpc();
    const afterPurchase = await program.account.product.fetch(product);
    expect(afterPurchase.stock.toNumber()).to.equal(7);

    await expectFailure(
      program.methods
        .adjustStock(new BN(1), { sale: {} }, null)
        .accounts({ store, product, authority: owner })
        .rpc()
    );
    await expectFailure(
      program.methods
        .adjustStock(new BN(1), { purchase: {} }, "X".repeat(65))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .adjustStock(new BN(-2), { sale: {} }, null)
      .accounts({ store, product, authority: owner })
      .rpc();
    const afterSale = await program.account.product.fetch(product);
    expect(afterSale.stock.toNumber()).to.equal(5);

    await expectFailure(
      program.methods
        .deleteProduct()
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await expectFailure(
      program.methods
        .decreaseStock(new BN(6))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .decreaseStock(new BN(5))
      .accounts({ store, product, authority: owner })
      .rpc();

    await program.methods
      .deleteProduct()
      .accounts({ store, product, authority: owner })
      .rpc();

    const deleted = await program.account.product.fetchNullable(product);
    expect(deleted).to.equal(null);
  });

  function deriveProduct(sku: string): PublicKey {
    return PublicKey.findProgramAddressSync(
      [Buffer.from("product"), store.toBuffer(), Buffer.from(sku, "utf8")],
      program.programId
    )[0];
  }

  async function expectFailure(promise: Promise<unknown>): Promise<void> {
    let failed = false;
    try {
      await promise;
    } catch {
      failed = true;
    }
    expect(failed).to.equal(true);
  }
});
