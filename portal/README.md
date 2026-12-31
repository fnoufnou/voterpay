# Your payout page

A small page that shows your voters what you owe and what you paid. They can fill in their address to see their own payouts, and those of the other validators they vote for.

The page is four plain files, without a build step or packages. It reads public figures from the IceRoot API in the visitor's browser. It doesn't talk to your server and it has no keys, so you can host it anywhere.

## Put it on your site

```sh
voterpay portal ~/payouts
```

This makes the folder and fills in the name of your validator. Upload the folder to your website, or use the folder of your website right away, such as `voterpay portal /var/www/html/payouts`.

Already have a page where it should go? Upload `style.css`, `config.js` and `app.js`, and add this:

```html
<link rel="stylesheet" href="style.css">
<div id="voterpay"></div>
<script src="config.js"></script>
<script src="app.js"></script>
```

## Make it yours

| File | What you change there |
|---|---|
| `config.js` | The heading, the number of periods, the network, and whether voters can check their other validators too |
| `style.css` | Colours, font and corners, all at the top |
| `index.html` | The page around it, such as your logo and menu |
| `app.js` | The texts and what the page shows |

Voterpay never changes files that are already there, so an update can't undo your work. You find the newest originals in `/opt/voterpay/portal`.

## Ask your AI tool

Give it this folder and the address of your website, and ask something like:

> Read README.md. Make this payout page look like my website. Change style.css and index.html, and leave the figures and the way app.js reads them as they are.

Rules for the AI tool:

- Keep every rule in `style.css` under `#voterpay`, so it can't change the rest of the site.
- Keep putting texts in with `textContent`. Never build HTML from what the API returns.
- Never ask visitors for a recovery phrase, a key or a login. Their public address is enough.
- Send one question at a time to the API, as `ask` does. More at once are refused.
- Amounts from the API are whole numbers in the smallest unit. Divide by 10^18 to get ROOT.
- Don't hide periods that weren't paid. The figures are public, and voters come here to check them.
