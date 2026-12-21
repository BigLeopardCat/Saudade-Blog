import './index.css'
import {type CSSProperties, useState} from "react";

interface SearchButtonProps {
    style?: CSSProperties
    value?: string
    onChange?: (value: string) => void
}

const SearchButton = ({style, value, onChange}: SearchButtonProps) => {
    const [isChecked, setChecked] = useState(true);

    return <div className="search_container" style={style}>
        <input className="checkbox" type="checkbox" checked={isChecked} onChange={() => setChecked(!isChecked)}/>
            <div className="mainbox">
                <div className="iconContainer">
                    <svg viewBox="0 0 512 512" height="1em" xmlns="http://www.w3.org/2000/svg" className="search_icon"><path d="M416 208c0 45.9-14.9 88.3-40 122.7L502.6 457.4c12.5 12.5 12.5 32.8 0 45.3s-32.8 12.5-45.3 0L330.7 376c-34.4 25.2-76.8 40-122.7 40C93.1 416 0 322.9 0 208S93.1 0 208 0S416 93.1 416 208zM208 352a144 144 0 1 0 0-288 144 144 0 1 0 0 288z"></path></svg>
                </div>
                <input
                    className="search_input"
                    placeholder="search"
                    type="text"
                    value={value}
                    onChange={onChange ? (e) => onChange(e.target.value) : undefined}
                />
            </div>
    </div>
}

export default SearchButton