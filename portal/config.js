// The settings of your payout page. `voterpay portal` fills in the name of your validator.
window.VOTERPAY = {
  validator: "YOUR_VALIDATOR",
  title: "Voter payouts", // the heading; "" leaves it out
  periods: 14, // how many payouts the table shows, at most 100
  allValidators: true, // voters can also check the other validators they vote for
  network: "testnet",
  token: "tROOT",
  api: "https://api-testnet.iceroot.com", // public and read-only, no key needed
  explorer: "https://scan.iceroot.com",
};
