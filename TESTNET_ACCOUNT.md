# Set up a HIP-4 testnet account

The **owner wallet** holds the test funds and approves the **API wallet** (agent). The test runner signs orders with the agent.

## What you need

Run SDK commands from the directory containing `testnet.just`. Use the same shell for setup and trading, or set the owner address and export the saved agent key path again in a new shell.

| Task | Requirements |
| --- | --- |
| Run the SDK account and trading examples | Rust 1.94.1 and its bundled Cargo via rustup, `just`, `zsh`, and HTTPS access to Hyperliquid testnet. Check the tools with the [runbook commands](TESTNET.md#before-you-start). |
| Create an owner and approve an agent in the app | A browser with a compatible EVM wallet. For the optional CLI owner, also install Foundry’s `cast` and use a wallet that can import its encrypted JSON file. |
| Fund the owner | Faucet eligibility or a funded testnet sender. The optional clearing transfer requires a configured `outcome-clearing` checkout with its `wallet.just`, Cargo, `cast`, and access to the funded sender’s encrypted keystore and password. |

List the recipes with `just testnet`. For the CLI owner path, run `just testnet::tools`. It prints the installed `cast` version, using Homebrew to install Foundry if `cast` is missing. Without Homebrew, follow the [Foundry installation guide](https://www.getfoundry.sh/introduction/installation/). The keystore command below was verified with Foundry 1.9.0. `just doctor` reports whether `cast` is on your path. All wallet and testnet steps here work without `jq`.

## Set up the owner and agent

1. **Create or choose the owner wallet.** In an EVM wallet such as Rabby or MetaMask, create an account, back up its recovery phrase privately, and connect it to the [Hyperliquid testnet app](https://app.hyperliquid-testnet.xyz/). Copy its public address and set it in the shell you’ll use for the test:

   ```sh
   owner_address='YOUR_OWNER_0x_ADDRESS'
   ```

   To create a password-encrypted owner keystore from the CLI instead, install Foundry’s `cast` and run:

   ```sh
   just testnet::create-owner
   owner_address="$(cast wallet address --keystore "$HOME/.config/outcome-testnet/owner")"
   ```

   Back up the encrypted JSON file and its password. Import the file into a wallet that supports encrypted JSON keystores and connect that owner to the testnet app so you can approve the agent in step 4.

2. **Fund the owner on testnet.** If the same address has previously deposited on Hyperliquid mainnet, it is eligible to claim mock USDC from the [testnet faucet](https://app.hyperliquid-testnet.xyz/drip). A freshly generated address alone does not qualify. For a fresh owner, arrange a transfer of testnet funds from an already funded Hyperliquid testnet account. Use the owner address as the recipient. [Faucet eligibility](https://hyperliquid.gitbook.io/hyperliquid-docs/onboarding/testnet-faucet)

   If you already operate a funded `outcome-clearing` checkout, its `wallet.just` can send HyperCore spot USDC directly to the new owner. The example below assumes the two checkouts are siblings. Adjust the path if needed. Confirm the recipient, that the configured token is USDC (`TOKEN_INDEX=0`), and the amount before unlocking the sender. Here `admin` is the funded sender role and `10` is an example amount in testnet USDC.

   ```sh
   (cd ../outcome-clearing && just wallet send-usdc admin "$owner_address" 10)
   ```

   Verify the credited balance in step 3. The retail runner trades on HyperCore and needs no HyperEVM gas for its orders.

3. **Check the spendable spot balance.** Look up the quote token for your chosen outcome in the testnet app. If the faucet credited your perps balance, move the required amount to spot in the app. If the market uses a different quote token, such as USDH, exchange enough testnet USDC for that token. Then run:

   ```sh
   just testnet::account "$owner_address"
   ```

   The formatted JSON report includes `spotBalances`, `positions`, `openOrders`, `activity` and `ledgerUpdates`. To show only balances, run `just testnet::account "$owner_address" | jq '.spotBalances'`. Find the quote token in that array. Its `total` minus `hold` should cover your intended buy and any exchange fees. The address is a command argument. You can also paste the public address directly.

4. **Create and approve the agent.** With the owner connected, open the [testnet API wallet page](https://app.hyperliquid-testnet.xyz/API), generate a dedicated agent, save its private key, and sign the approval with the owner. Keep the owner’s private key in its wallet. Store only the agent key in a private file outside the checkout. The following creates an empty, owner-only file with a unique name. Open it in your editor and paste the agent key as a single line of 64 hex digits, optionally prefixed with `0x`.

   ```sh
   mkdir -p -m 700 "$HOME/.config/outcome-testnet"
   export HL_TESTNET_AGENT_KEY_FILE="$(mktemp "$HOME/.config/outcome-testnet/agent.XXXXXXXX")"
   vi "$HL_TESTNET_AGENT_KEY_FILE"
   ```

   Keep this file path for subsequent runs. The runner derives the signer address from the key and checks that Hyperliquid lists it as an agent of the owner address you pass before signing. Run one lifecycle at a time per agent.

Choose the signed check you want to run in the same shell:

- `just testnet::orders "$owner_address"` places, modifies and cancels a post-only buy.
- `just testnet::trade "$owner_address"` runs that lifecycle, then attempts an immediate-or-cancel buy and verifies the builder codes. Executed shares remain in the account.

The setup examples use `owner_address` as a local shortcut for the public address. Only `HL_TESTNET_AGENT_KEY_FILE` needs to be exported for automatic trading. See the [trade runbook](TESTNET.md#run-with-automatic-market-selection).
