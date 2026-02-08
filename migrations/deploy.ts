import * as anchor from "@coral-xyz/anchor";

module.exports = async function (provider: anchor.AnchorProvider) {
  anchor.setProvider(provider);
  // Program deployment handled by Anchor. This hook can seed initial pools if desired.
};
