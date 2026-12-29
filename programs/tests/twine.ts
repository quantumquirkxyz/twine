import * as anchor from "@anchor-lang/core";
import { web3 } from "@anchor-lang/core";
import { expect } from "chai";

describe("twine-program", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const workspace: any = (anchor as any).workspace;
  const program: any = workspace.TwineProgram;
  const owner = provider.wallet.publicKey;
  const [store] = web3.PublicKey.findProgramAddressSync(
    [Buffer.from("store"), owner.toBuffer()],
    program.programId
  );

  it("enforces Store, manager, product, and stock invariants", async () => {
    await program.methods
      .initializeStore()
      .accounts({
        store,
        owner,
        systemProgram: web3.SystemProgram.programId,
      })
      .rpc();

    const initialStore = await program.account.store.fetch(store);
    expect(initialStore.owner.equals(owner)).to.equal(true);
    expect(initialStore.managerCount).to.equal(0);

    await expectFailure(
      program.methods.addManager(owner).accounts({ store, owner }).rpc()
    );

    const managers = Array.from({ length: 16 }, () => web3.Keypair.generate());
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
        .addManager(web3.Keypair.generate().publicKey)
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
        .createProduct("lowercase", "Invalid", new anchor.BN(100))
        .accounts({
          store,
          product: deriveProduct("lowercase"),
          authority: owner,
          systemProgram: web3.SystemProgram.programId,
        })
        .rpc()
    );

    await expectFailure(
      program.methods
        .createProduct("ITEM-1", "Widget", new anchor.BN(0))
        .accounts({
          store,
          product: deriveProduct("ITEM-1"),
          authority: owner,
          systemProgram: web3.SystemProgram.programId,
        })
        .rpc()
    );

    const product = deriveProduct("ITEM-1");
    await program.methods
      .createProduct("ITEM-1", " Widget ", new anchor.BN(250))
      .accounts({
        store,
        product,
        authority: owner,
        systemProgram: web3.SystemProgram.programId,
      })
      .rpc();

    const registered = await program.account.product.fetch(product);
    expect(registered.name).to.equal("Widget");
    expect(registered.price.toNumber()).to.equal(250);
    expect(registered.stock.toNumber()).to.equal(0);

    await expectFailure(
      program.methods
        .increaseStock(new anchor.BN(0))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .increaseStock(new anchor.BN(5))
      .accounts({ store, product, authority: owner })
      .rpc();

    await expectFailure(
      program.methods
        .deleteProduct()
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await expectFailure(
      program.methods
        .decreaseStock(new anchor.BN(6))
        .accounts({ store, product, authority: owner })
        .rpc()
    );

    await program.methods
      .decreaseStock(new anchor.BN(5))
      .accounts({ store, product, authority: owner })
      .rpc();

    await program.methods
      .deleteProduct()
      .accounts({ store, product, authority: owner })
      .rpc();

    const deleted = await program.account.product.fetchNullable(product);
    expect(deleted).to.equal(null);
  });

  function deriveProduct(sku: string): web3.PublicKey {
    return web3.PublicKey.findProgramAddressSync(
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
