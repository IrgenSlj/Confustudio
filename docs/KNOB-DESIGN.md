# Make your own knob

Design a cap you'd want to turn on a real instrument. Try a favourite object, a material that catches the light, or a shape you can recognise at a glance.

## Make the artwork

1. Start with a square transparent canvas. Use 256 × 256 pixels and centre the shaft at (128, 128).
2. Keep the cap silhouette inside the middle 66% of the canvas (about 168 pixels across at 256 × 256). The app draws the ring and keeps the full control available for touch, keys, and scrolling.
3. Draw the pointer at twelve o'clock. Make it stand out from the cap by at least 3:1. On the instrument, the art turns through 270° with the value.
4. Save a PNG at up to 512 × 512 pixels and under 180 KB. The filename becomes the library label.
5. In GB-1, open **Settings**, then **Swap knobs**. Choose BPM, Swing, or one of four Instrument source knobs and use **Import design**. Turn it, try a different cap on the next slot, and check both Studio and Stage themes. The knob retains its value and behaviour.

## Share your design

Select the imported cap and use **Share file** to download a `.confu-cap.json` file. Another player can import that file directly from the same library. The format is `confu.cap-art/1` with a `name`, an optional `author`, and the square PNG as a base64 `artwork` data URL. These files contain the cap only. Assignments live in local app preferences.

For the contributor challenge, open a pull request with your shared cap file, an instrument screenshot showing it beside another cap, and a short note describing what inspired it. Include a CC0-1.0 or CC-BY-4.0 declaration for your original artwork. With CC-BY, include the name to credit.

## Built-in designs

The Claude Design collection in [the cap directory](../app/src/gb1/design/caps/) contains the original `confu.cap/1` recipes and the supplied cap portraits, with their reference LED rings removed. Use those recipes and the included [schema](../app/src/gb1/design/caps/cap.schema.json) if you also want to submit a material or geometry recipe. The browser library uses the portrait artwork.
