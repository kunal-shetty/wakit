# Setting up wakit

You need a Facebook account, a computer, and your phone. Everything here is free to start.

## 1. Install wakit

[Download wakit](https://github.com/kunal-shetty/wakit/releases/latest) and open it. It is not code-signed yet, so your computer warns you the first time:

- **Windows:** press **More info**, then **Run anyway**.
- **Mac:** drag wakit to Applications and open it. When it is blocked, go to **System Settings > Privacy & Security** and press **Open Anyway**.
- **Linux:** make the AppImage executable, or install the deb.

## 2. Get your address

WhatsApp needs somewhere to deliver messages. ngrok gives you a free address that does not change.

1. Press **Open ngrok** and make an account.
2. Press **Show me the code** and copy the text under **Your Authtoken**.
3. Paste it into wakit and press **Continue**.

If you already use ngrok on this computer, press **Use it** instead.

## 3. Bring your number

1. Press **Open Meta** and sign in with Facebook.
2. No app yet? Press **Create app**, pick the **WhatsApp** option, and follow the steps. Meta may ask you to make a business portfolio; that is free too.
3. In your app, open **WhatsApp > API Setup**.
4. Press **Generate access token**, copy it, and paste it into wakit.

Meta gives you a **test number** to start with. It only talks to phones you put on its list: on API Setup, open the **To** list and add your own phone. You can add a real number later on the same page.

## 4. Link Meta

![The link step](docs/link.jpg)

1. Press **Open the page** to go to **WhatsApp > Configuration**.
2. Under **Webhook**, paste the **Callback URL** and the **Verify token** from wakit. Press **Verify and save**. wakit turns green by itself.
3. In the list of webhook fields, find **messages** and switch on **Subscribe**. Without this, nothing arrives.

Or open **let wakit do all of this for me** and paste your app secret.

## 5. Say hi

![A message and its answer in wakit](docs/hello.jpg)

Send **hi** to your number from your phone. Your message and the answer both show up in wakit. Press **Finish**.

## What to do next

wakit shows these one at a time on its Messages page.

### Get a key that lasts

The access token from API Setup stops working after about a day. Replace it once:

1. Open [System users](https://business.facebook.com/settings/system-users) and add one with the **Admin** role.
2. Press **Assign assets**. Give it full control of your app and of your WhatsApp account.
3. Press **Generate token**, choose your app, and set it to **never** expire.
4. Tick `whatsapp_business_messaging` and `whatsapp_business_management`, and copy the token.
5. In wakit, go to **Settings > Change key** and paste it.

### Teach it about your business

On **Replies**, add a free key from [Groq](https://console.groq.com/keys). Then write what the AI should know: your hours, prices, address and common questions. It repeats this to people, so leave out anything private.

### Keep it running

Turn on **Start with this computer** in Settings. Closing the window keeps wakit working; its icon stays near the clock. To answer while your computer is off, [run it on a server](README.md#run-it-on-a-server).

### Use it in your own project

**Use in your code** has lines to copy for JavaScript, Python, PHP and curl. [Everything it can do](README.md#use-it-from-your-app).

## When something does not work

| What you see | What to do |
|---|---|
| Meta says the callback URL could not be validated | Check that the light in wakit says online, and that you copied both values whole |
| Meta is linked, but messages do not arrive | Subscribe to **messages** on the Configuration page. With a test number, add your phone to its list |
| "Meta did not accept the access token" | It has expired, or part of it is missing. Make a new one |
| "Not delivered" next to a message | Free text only arrives within 24 hours of the person's last message. To write first, use an approved template |
| "ngrok is already running somewhere else" | Close the other ngrok window. wakit tries again by itself |
| Answers are short and always the same | The AI is off. Add a Groq key on **Replies** |

Still stuck? [Ask here](https://github.com/kunal-shetty/wakit/issues). Leave your keys out of the message.
